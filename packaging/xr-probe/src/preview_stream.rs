//! Bounded, read-only Anvil streaming. Decode on a worker; publish complete
//! windows between frames and keep the last valid terrain on any failure.
use std::{
    collections::BTreeMap,
    ops::RangeInclusive,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

use anyhow::{Context, Result, ensure};

use crate::region_preview::{DiskPreview, Patch};

const FIRST: i32 = -6;
const LAST: i32 = 0;
const START: [i32; 2] = [-1, 0];
type Rows = BTreeMap<i32, Arc<Patch>>;
type Reply = (Vec<i32>, Result<Rows>);

pub(crate) struct Stream {
    first: i32,
    spawn: Rows,
    visible: Rows,
    ready: Rows,
    request: Option<Sender<Vec<i32>>>,
    reply: Receiver<Reply>,
    worker: Option<JoinHandle<()>>,
    pending: bool,
    failed: Option<Vec<i32>>,
}

impl Stream {
    pub(crate) fn new() -> Result<Self> {
        Self::with_loader(FIRST, Patch::bundled_row)
    }

    pub(crate) fn disk(source: DiskPreview, rows: i32) -> Result<Self> {
        Self::with_loader(1 - rows, move |row| source.row(row))
    }

    fn with_loader(
        first: i32,
        load: impl Fn(i32) -> Result<Patch> + Send + 'static,
    ) -> Result<Self> {
        let spawn = START
            .into_iter()
            .map(|row| Ok((row, Arc::new(load(row)?))))
            .collect::<Result<Rows>>()?;
        ensure!(
            [-1, 0]
                .into_iter()
                .all(|x| [-1_i32, 0].into_iter().all(|z| {
                    let p = &spawn[&z.div_euclid(16)];
                    p.get([x, -1, z]).is_some() && (0..=2).all(|y| p.get([x, y, z]).is_none())
                })),
            "preview region spawn needs floor and clearance"
        );
        let visible = spawn.clone();
        let (send, receive) = mpsc::channel::<Vec<i32>>();
        let (send_result, reply) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("horizon-xr-preview".into())
            .spawn(move || {
                while let Ok(rows) = receive.recv() {
                    let decoded = rows
                        .iter()
                        .map(|&row| {
                            let patch =
                                load(row).with_context(|| format!("preview chunk row {row}"))?;
                            Ok((row, Arc::new(patch)))
                        })
                        .collect();
                    if send_result.send((rows, decoded)).is_err() {
                        break;
                    }
                }
            })
            .context("start XR chunk decoder")?;
        Ok(Self {
            first,
            spawn,
            visible,
            ready: Rows::new(),
            request: Some(send),
            reply,
            worker: Some(worker),
            pending: false,
            failed: None,
        })
    }

    pub(crate) fn get(&self, cell: [i32; 3]) -> Option<u16> {
        self.visible.get(&cell[2].div_euclid(16))?.get(cell)
    }

    pub(crate) fn z_range(&self) -> RangeInclusive<i32> {
        let first = *self.visible.first_key_value().expect("visible rows").0;
        let last = *self.visible.last_key_value().expect("visible rows").0;
        first * 16..=(last * 16 + 15).min(3)
    }

    pub(crate) fn reset(&mut self) {
        self.visible = self.spawn.clone();
        self.ready.clear();
        self.failed = None;
    }

    pub(crate) fn update(&mut self, z: i32) -> bool {
        let center = z.div_euclid(16).clamp(self.first, LAST);
        let wanted = (center - 1).max(self.first)..=(center + 1).min(LAST);
        let reply = self.reply.try_recv().ok();
        if reply.is_none() && (self.pending || self.visible.keys().copied().eq(wanted.clone())) {
            return false;
        }
        if let Some((rows, result)) = reply {
            self.pending = false;
            match result {
                Ok(decoded) => self.ready.extend(decoded),
                Err(error) => {
                    crate::info(format_args!(
                        "XR stream kept the last intact window: {error:#}"
                    ));
                    self.failed = Some(rows);
                }
            }
        }
        self.ready.retain(|row, _| wanted.contains(row));
        let mut available = self.visible.clone();
        available.extend(self.spawn.clone());
        available.extend(self.ready.clone());
        let missing: Vec<_> = wanted
            .clone()
            .filter(|row| !available.contains_key(row))
            .collect();
        if !missing.is_empty() {
            if !self.pending && self.failed.as_ref() != Some(&missing) {
                self.pending = self
                    .request
                    .as_ref()
                    .is_some_and(|s| s.send(missing).is_ok());
            }
            return false;
        }
        if self.visible.keys().copied().eq(wanted.clone()) {
            self.ready.clear();
            return false;
        }
        available.retain(|row, _| wanted.contains(row));
        self.visible = available;
        self.ready.clear();
        true
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.request.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn publish_worker_reply(stream: &mut Stream, z: i32) -> bool {
        assert!(!stream.update(z), "do not publish an incomplete window");
        // Wait without sleeps for the worker result, then put it back through
        // the same publication path the frame loop uses.
        let result = stream.reply.recv_timeout(Duration::from_secs(3)).unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        let original = std::mem::replace(&mut stream.reply, rx);
        let published = stream.update(z);
        stream.reply = original;
        published
    }

    fn load(stream: &mut Stream, z: i32) {
        assert!(publish_worker_reply(stream, z));
    }

    #[test]
    fn streams_copied_regions_without_writing_or_publishing_a_partial_window() {
        use crate::region_preview::tests::Fixture;
        use std::{collections::BTreeMap, fs};

        let fixture = Fixture::new();
        fs::write(fixture.0.join("origin.txt"), "0 64 0 4").unwrap();
        let mut files = BTreeMap::new();
        // Row -3 is declared but missing. Startup should only load -1 and 0.
        for x in [-1, 0] {
            for z in -2..=0 {
                let file = fixture.write(x, z, "minecraft:cobblestone");
                files.insert(file.clone(), fs::read(file).unwrap());
            }
        }
        let source = DiskPreview::open(&fixture.0).unwrap().unwrap();
        let rows = source.rows.unwrap();
        let mut stream = Stream::disk(source, rows).unwrap();
        assert_eq!(stream.z_range(), -16..=3);
        assert_eq!(stream.get([0, -1, -22]), None);
        load(&mut stream, -8);
        assert_eq!(stream.z_range(), -32..=3);
        assert_eq!(stream.get([0, -1, -22]), Some(0));
        assert!(!publish_worker_reply(&mut stream, -22));
        assert_eq!(stream.z_range(), -32..=3);
        assert_eq!(stream.get([0, -1, -22]), Some(0));
        for (path, original) in files {
            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn prefetches_and_releases_rows_while_preserving_the_spawn() {
        let mut stream = Stream::new().unwrap();
        assert_eq!(stream.z_range(), -16..=3);
        assert_eq!(stream.get([0, -1, -22]), None);
        load(&mut stream, -8);
        assert_eq!(stream.z_range(), -32..=3);
        assert!(stream.get([0, -1, -22]).is_some());
        load(&mut stream, -22);
        assert_eq!(stream.z_range(), -48..=-1);
        load(&mut stream, -40);
        assert_eq!(stream.z_range(), -64..=-17);
        assert_eq!(stream.get([0, -1, -6]), None);
        assert!(stream.get([0, -1, -50]).is_some());
        assert_eq!(stream.visible.len(), 3);
        stream.reset();
        assert_eq!(stream.z_range(), -16..=3);
        assert!(stream.get([0, -1, 0]).is_some());
    }
}
