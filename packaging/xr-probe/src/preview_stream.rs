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
// Bound coordinates well inside the useful precision of the f32 renderer.
pub(crate) const GENERATED_BOUND: i32 = 2048;
const START: [i32; 2] = [-1, 0];
type Tile = [i32; 2];
type Tiles = BTreeMap<Tile, Arc<Patch>>;
type Reply = (Vec<Tile>, Result<Tiles>);

#[derive(Clone, Copy)]
enum Extent {
    Strip { first: i32 },
    Grid { x_bounds: Tile, z_bounds: Tile },
}

impl Extent {
    fn tile(self, x: i32, z: i32) -> Tile {
        [
            if matches!(self, Self::Grid { .. }) {
                x.div_euclid(16)
            } else {
                0
            },
            z.div_euclid(16),
        ]
    }

    fn neighbors(self, x: i32, z: i32) -> Vec<Tile> {
        let [x, z] = self.tile(x, z);
        let near = |at: i32, lo: i32, hi: i32| {
            let at = at.clamp(lo, hi);
            (at - 1).max(lo)..=(at + 1).min(hi)
        };
        match self {
            Self::Strip { first } => near(z, first, LAST).map(|z| [0, z]).collect(),
            Self::Grid {
                x_bounds: [xmin, xmax],
                z_bounds: [zmin, zmax],
            } => near(x, xmin, xmax)
                .flat_map(|x| near(z, zmin, zmax).map(move |z| [x, z]))
                .collect(),
        }
    }

    fn spawn(self) -> Vec<Tile> {
        match self {
            Self::Strip { .. } => START.map(|z| [0, z]).to_vec(),
            Self::Grid { .. } => START
                .into_iter()
                .flat_map(|x| START.map(move |z| [x, z]))
                .collect(),
        }
    }
}

pub(crate) struct Stream {
    extent: Extent,
    spawn: Tiles,
    visible: Tiles,
    ready: Tiles,
    request: Option<Sender<Vec<Tile>>>,
    reply: Receiver<Reply>,
    worker: Option<JoinHandle<()>>,
    pending: bool,
    failed: Option<Vec<Tile>>,
}

impl Stream {
    pub(crate) fn new() -> Result<Self> {
        Self::with_loader(
            Extent::Grid {
                x_bounds: [-GENERATED_BOUND, GENERATED_BOUND - 1],
                z_bounds: [-GENERATED_BOUND, GENERATED_BOUND - 1],
            },
            |tile @ [x, z]| {
                if (-2..=2).contains(&x) && (FIRST..=LAST).contains(&z) {
                    Patch::bundled_tile(tile)
                } else {
                    Ok(Patch::generated_tile(tile))
                }
            },
        )
    }

    pub(crate) fn disk(source: DiskPreview, rows: i32) -> Result<Self> {
        Self::with_loader(Extent::Strip { first: 1 - rows }, move |[_, z]| {
            source.row(z)
        })
    }

    pub(crate) fn grid(source: DiskPreview, radius: Tile) -> Result<Self> {
        let [rx, rz] = radius;
        Self::with_loader(
            Extent::Grid {
                x_bounds: [-rx, rx],
                z_bounds: [-rz, rz],
            },
            move |tile| source.tile(tile),
        )
    }

    fn with_loader(
        extent: Extent,
        load: impl Fn(Tile) -> Result<Patch> + Send + 'static,
    ) -> Result<Self> {
        let spawn = extent
            .spawn()
            .into_iter()
            .map(|tile| Ok((tile, Arc::new(load(tile)?))))
            .collect::<Result<Tiles>>()?;
        ensure!(
            [-1, 0]
                .into_iter()
                .all(|x| [-1_i32, 0].into_iter().all(|z| {
                    let p = &spawn[&extent.tile(x, z)];
                    p.get([x, -1, z]).is_some() && (0..=2).all(|y| p.get([x, y, z]).is_none())
                })),
            "preview region spawn needs floor and clearance"
        );
        let visible = spawn.clone();
        let (send, receive) = mpsc::channel::<Vec<Tile>>();
        let (send_result, reply) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("horizon-xr-preview".into())
            .spawn(move || {
                while let Ok(rows) = receive.recv() {
                    let decoded = rows
                        .iter()
                        .map(|&row| {
                            let patch =
                                load(row).with_context(|| format!("preview tile {row:?}"))?;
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
            extent,
            spawn,
            visible,
            ready: Tiles::new(),
            request: Some(send),
            reply,
            worker: Some(worker),
            pending: false,
            failed: None,
        })
    }

    pub(crate) fn contains(&self, [x, _, z]: [i32; 3]) -> bool {
        self.visible.contains_key(&self.extent.tile(x, z))
    }

    pub(crate) fn get(&self, cell: [i32; 3]) -> Option<u16> {
        self.visible
            .get(&self.extent.tile(cell[0], cell[2]))?
            .get(cell)
    }

    pub(crate) fn x_range(&self) -> RangeInclusive<i32> {
        if matches!(self.extent, Extent::Strip { .. }) {
            return crate::world::X;
        }
        let first = self
            .visible
            .keys()
            .map(|k| k[0])
            .min()
            .expect("visible tiles");
        let last = self
            .visible
            .keys()
            .map(|k| k[0])
            .max()
            .expect("visible tiles");
        first * 16..=last * 16 + 15
    }

    pub(crate) fn z_range(&self) -> RangeInclusive<i32> {
        let first = self
            .visible
            .keys()
            .map(|k| k[1])
            .min()
            .expect("visible tiles");
        let last = self
            .visible
            .keys()
            .map(|k| k[1])
            .max()
            .expect("visible tiles");
        let end = last * 16 + 15;
        first * 16..=if matches!(self.extent, Extent::Strip { .. }) {
            end.min(3)
        } else {
            end
        }
    }

    pub(crate) fn reset(&mut self) {
        self.visible = self.spawn.clone();
        self.ready.clear();
        self.failed = None;
    }

    pub(crate) fn update(&mut self, x: i32, z: i32) -> bool {
        let wanted = self.extent.neighbors(x, z);
        let reply = self.reply.try_recv().ok();
        if reply.is_none()
            && (self.pending || self.visible.keys().copied().eq(wanted.iter().copied()))
        {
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
            .iter()
            .copied()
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
        if self.visible.keys().copied().eq(wanted.iter().copied()) {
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
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    pub(crate) fn publish_worker_reply(stream: &mut Stream, x: i32, z: i32) -> bool {
        assert!(!stream.update(x, z), "do not publish an incomplete window");
        // Wait without sleeps for the worker result, then put it back through
        // the same publication path the frame loop uses.
        let result = stream.reply.recv_timeout(Duration::from_secs(3)).unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        let original = std::mem::replace(&mut stream.reply, rx);
        let published = stream.update(x, z);
        stream.reply = original;
        published
    }

    pub(crate) fn keep_up_with_player(stream: &mut Stream, x: i32, z: i32) {
        let wanted = stream.extent.neighbors(x, z);
        if !stream.visible.keys().copied().eq(wanted.iter().copied()) {
            assert!(publish_worker_reply(stream, x, z));
        }
    }

    #[test]
    fn procedural_window_crosses_all_old_edges_and_stays_bounded() {
        for (start, delta) in [
            ([46, 0], [1, 0]),
            ([-30, 0], [-1, 0]),
            ([0, 14], [0, 1]),
            ([0, -94], [0, -1]),
        ] {
            let mut s = Stream::new().unwrap();
            let at = |i| [start[0] + delta[0] * i, start[1] + delta[1] * i];
            let [x, z] = at(30);
            keep_up_with_player(&mut s, x, z);
            let block = [x, -1, z];
            let floor = s.get(block);
            assert!(floor.is_some());
            for i in [55, 85, 110, 30] {
                let [x, z] = at(i);
                keep_up_with_player(&mut s, x, z);
                assert!(s.get([x, -1, z]).is_some());
                assert_eq!(s.visible.len(), 9);
            }
            assert_eq!(s.get(block), floor);
            s.reset();
            assert!(s.get(block).is_none());
            assert!(s.get([0, -1, 0]).is_some());
        }
    }

    fn load(stream: &mut Stream, z: i32) {
        assert!(publish_worker_reply(stream, 0, z));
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
        assert!(!publish_worker_reply(&mut stream, 0, -22));
        assert_eq!(stream.z_range(), -32..=3);
        assert_eq!(stream.get([0, -1, -22]), Some(0));
        for (path, original) in files {
            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn streams_a_grid_east_then_south_across_real_region_seams() {
        use crate::region_preview::tests::Fixture;
        use std::fs;

        let fixture = Fixture::new();
        fs::write(fixture.0.join("origin.txt"), "0 64 0 5 5").unwrap();
        for x in -2..=2 {
            for z in -2..=2 {
                fixture.write(x, z, "minecraft:cobblestone");
            }
        }
        let source = DiskPreview::open(&fixture.0).unwrap().unwrap();
        let radius = source.grid.unwrap();
        let mut stream = Stream::grid(source, radius).unwrap();
        assert_eq!(stream.x_range(), -16..=15);
        assert_eq!(stream.z_range(), -16..=15);
        assert!(stream.get([20, -1, 0]).is_none());
        assert!(publish_worker_reply(&mut stream, 0, 0));
        assert_eq!(stream.x_range(), -16..=31);
        assert_eq!(stream.get([20, -1, 0]), Some(0));
        assert!(publish_worker_reply(&mut stream, 20, 0));
        assert_eq!(stream.x_range(), 0..=47);
        assert_eq!(stream.get([40, -1, 0]), Some(0));
        assert!(stream.get([40, -1, 40]).is_none());
        assert!(publish_worker_reply(&mut stream, 20, 20));
        assert_eq!(stream.z_range(), 0..=47);
        assert_eq!(stream.get([40, -1, 40]), Some(0));
        assert!(stream.get([-8, -1, 0]).is_none());
        assert_eq!(stream.visible.len(), 9);
        stream.reset();
        assert_eq!(stream.get([0, -1, 0]), Some(0));
        assert!(stream.get([40, -1, 40]).is_none());
    }

    #[test]
    fn bundled_map_prefetches_in_both_directions_and_preserves_spawn() {
        let mut stream = Stream::new().unwrap();
        assert_eq!(stream.z_range(), -16..=15);
        assert!(stream.get([20, 3, 4]).is_none());
        assert!(stream.get([-20, 2, 4]).is_none());
        assert!(publish_worker_reply(&mut stream, 0, 0));
        assert_eq!(stream.get([20, 3, 4]), Some(3));
        assert!(stream.get([33, 3, 4]).is_none());
        assert!(publish_worker_reply(&mut stream, 17, 0));
        assert_eq!(stream.get([33, 3, 4]), Some(3));
        stream.reset();
        assert!(publish_worker_reply(&mut stream, -4, 0));
        assert_eq!(
            stream.get([-20, 2, 4]),
            Some(crate::preview_registry::LOG_Y)
        );
        load(&mut stream, -22);
        assert_eq!(stream.z_range(), -48..=-1);
        load(&mut stream, -40);
        assert_eq!(stream.z_range(), -64..=-17);
        assert!(stream.get([0, -1, -6]).is_none());
        assert_eq!(stream.visible.len(), 9);
        stream.reset();
        assert_eq!(stream.z_range(), -16..=15);
        assert!(stream.get([0, -1, 0]).is_some());
    }
}
