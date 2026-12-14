//! Horizon's canonical block positions, paletted sections and Anvil/NBT
//! persistence for the small XR arena. This is not a general save importer.
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use horizon_core::{
    nbt::{Compound, JavaString, Limits, NamedTag, Tag},
    position::{BlockPos, ChunkPos},
};
use horizon_world::{
    DATA_VERSION,
    chunk::{BlockState, ChunkData, PalettedContainer},
    compression::Compression,
    region::{ChunkRecord, RegionFile},
};

const FORMAT: &str = "horizon_xr_arena_v1";
const BLOCKS: [&str; 4] = [
    "minecraft:air",
    "minecraft:grass_block",
    "minecraft:dirt",
    "minecraft:stone",
];
type Sections = BTreeMap<i8, PalettedContainer>;

pub(crate) struct Grid {
    chunks: HashMap<ChunkPos, Sections>,
    tags: [Tag; 4],
    #[cfg(feature = "horizon-mesh-probe")]
    extra: [Tag; crate::preview_registry::EXTRA_MATERIALS.len()],
}

impl Grid {
    pub(crate) fn new() -> Self {
        Self {
            chunks: HashMap::new(),
            #[cfg(feature = "horizon-mesh-probe")]
            extra: crate::preview_registry::EXTRA_MATERIALS.map(crate::preview_registry::extra_tag),
            tags: BLOCKS.map(|name| {
                BlockState {
                    name: name.into(),
                    properties: Default::default(),
                }
                .to_nbt()
            }),
        }
    }

    pub(crate) fn get(&self, p: [i32; 3]) -> Option<u16> {
        let p = pos(p);
        let tag = self
            .chunks
            .get(&p.chunk())?
            .get(&(p.section().y as i8))?
            .get(p.section_index())
            .ok()?;
        match self.tags.iter().position(|t| t == tag) {
            Some(1) => Some(0),
            Some(2) => Some(2),
            Some(3) => Some(3),
            #[cfg(feature = "horizon-mesh-probe")]
            None => self
                .extra
                .iter()
                .position(|item| item == tag)
                .map(|i| crate::preview_registry::EXTRA_MATERIALS[i]),
            _ => None,
        }
    }

    pub(crate) fn set(&mut self, p: [i32; 3], value: Option<u16>) -> Result<()> {
        let p = pos(p);
        let y = i8::try_from(p.section().y)?;
        let value = match value {
            None => &self.tags[0],
            Some(0) => &self.tags[1],
            Some(2) => &self.tags[2],
            Some(3) => &self.tags[3],
            #[cfg(feature = "horizon-mesh-probe")]
            Some(material) => {
                &self.extra[crate::preview_registry::EXTRA_MATERIALS
                    .iter()
                    .position(|&id| id == material)
                    .context("unsupported XR arena material")?]
            }
            #[cfg(not(feature = "horizon-mesh-probe"))]
            _ => anyhow::bail!("unsupported XR arena material"),
        };
        let sections = self.chunks.entry(p.chunk()).or_default();
        let section = match sections.entry(y) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(PalettedContainer::uniform(self.tags[0].clone(), 4096, 4)?)
            }
        };
        section.set(p.section_index(), value.clone())?;
        Ok(())
    }

    pub(crate) fn snapshot(&self, p: [i32; 3]) -> Option<(ChunkPos, Sections)> {
        let key = pos(p).chunk();
        Some((key, self.chunks.get(&key)?.clone()))
    }

    pub(crate) fn load(&mut self, dir: &Path) -> Result<()> {
        // Read only the original arena's known columns, not arbitrary maps.
        let mut loaded = HashMap::new();
        for x in -1..=0 {
            for z in -1..=0 {
                let key = ChunkPos::new(x, z);
                let path = region_path(dir, key);
                let metadata = match fs::metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => {
                        return Err(error).with_context(|| format!("inspect XR region {x},{z}"));
                    }
                };
                // RegionFile's general-purpose reader can treat a short or missing header
                // as an empty region. Each XR region exists only after a saved chunk, so
                // treat an existing file without that record as unreadable, not new.
                ensure!(
                    metadata.is_file() && metadata.len() >= 8192,
                    "truncated XR region {x},{z}"
                );
                let mut file =
                    RegionFile::open(&path).with_context(|| format!("open XR region {x},{z}"))?;
                let record = file
                    .read(key)?
                    .with_context(|| format!("XR region {x},{z} has no arena chunk"))?;
                loaded.insert(key, self.decode(record, key)?);
            }
        }
        // Never install a partially loaded world if one of its columns is invalid.
        self.chunks.extend(loaded);
        Ok(())
    }

    fn decode(&self, record: ChunkRecord, key: ChunkPos) -> Result<Sections> {
        let root = record.nbt(Limits::default())?;
        ensure!(
            matches!(root.tag, Tag::Compound(_)),
            "XR save root is not a compound"
        );
        ensure!(
            root.tag.get("HorizonXRFormat") == Some(&Tag::String(JavaString::from(FORMAT))),
            "not a Horizon XR arena save"
        );
        let data = ChunkData::new(root)?;
        ensure!(data.position() == key, "XR save chunk position mismatch");
        let mut sections = Sections::new();
        let Some(Tag::List(tags)) = data.root().tag.get("sections") else {
            anyhow::bail!("missing XR sections")
        };
        for tag in tags {
            let Some(Tag::Byte(y)) = tag.get("Y") else {
                anyhow::bail!("missing XR section height")
            };
            ensure!(*y == -1 || *y == 0, "unexpected XR section");
            let contents = tag.get("block_states").context("missing XR block states")?;
            let section = PalettedContainer::from_nbt(contents, 4096, 4)?;
            for i in 0..4096 {
                let material = section.get(i)?;
                let supported = self.tags.contains(material);
                #[cfg(feature = "horizon-mesh-probe")]
                let supported = supported || self.extra.contains(material);
                ensure!(supported, "unsupported block in XR arena save");
                // The original floor is an invariant, even after reloading edited chunks.
                if *y == -1 && i >> 8 == 15 {
                    let [x, z] = [
                        key.x * 16 + (i & 15) as i32,
                        key.z * 16 + ((i >> 4) & 15) as i32,
                    ];
                    if let Some(expected) = self.get([x, -1, z]) {
                        let expect_tag = match expected {
                            0 => 1,
                            2 => 2,
                            _ => 3,
                        };
                        ensure!(
                            *material == self.tags[expect_tag],
                            "protected floor does not match"
                        );
                    }
                }
            }
            sections.insert(*y, section);
        }
        ensure!(
            sections.contains_key(&-1) && sections.contains_key(&0),
            "incomplete XR arena chunk"
        );
        Ok(sections)
    }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos::new(x, y, z)
}

fn region_path(dir: &Path, key: ChunkPos) -> PathBuf {
    dir.join(format!("r.{}.{}.mca", key.x >> 5, key.z >> 5))
}

fn tag(fields: impl IntoIterator<Item = (&'static str, Tag)>) -> Tag {
    Tag::Compound(
        fields
            .into_iter()
            .map(|(key, value)| (JavaString::from(key), value))
            .collect::<Compound>(),
    )
}

fn write(dir: &Path, key: ChunkPos, sections: Sections) -> Result<()> {
    let sections = sections
        .into_iter()
        .map(|(y, section)| tag([("Y", Tag::Byte(y)), ("block_states", section.to_nbt())]))
        .collect();
    let data = ChunkData::new(NamedTag {
        name: JavaString::from(""),
        tag: tag([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("xPos", Tag::Int(key.x)),
            ("zPos", Tag::Int(key.z)),
            ("HorizonXRFormat", Tag::String(JavaString::from(FORMAT))),
            ("sections", Tag::List(sections)),
        ]),
    })?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs()) as u32;
    let record =
        ChunkRecord::from_nbt(data.root(), Compression::Zlib, timestamp, Limits::default())?;
    let mut file = RegionFile::open_writable(region_path(dir, key), true)?;
    file.write(key, &record)?;
    file.sync()?;
    Ok(())
}

#[derive(Default)]
struct Queue {
    latest: HashMap<ChunkPos, Sections>,
    closing: bool,
}

pub(crate) struct Writer {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    task: Option<JoinHandle<()>>,
    _exclusive: fs::File,
}

impl Writer {
    pub(crate) fn start(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let exclusive = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("world.lock"))?;
        // Rust 1.95's File::try_lock returns Unsupported on Android.
        // rustix issues the native Unix flock on both the Quest and Linux.
        use rustix::fs::{FlockOperation, flock};
        flock(&exclusive, FlockOperation::NonBlockingLockExclusive).map_err(|errno| {
            if errno == rustix::io::Errno::WOULDBLOCK {
                anyhow::anyhow!("the XR arena is already open")
            } else {
                anyhow::Error::from(std::io::Error::from(errno)).context("lock the private XR save")
            }
        })?;
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let iterator = queue.clone();
        let task = thread::Builder::new()
            .name("xr-chunk-save".into())
            .spawn(move || {
                let (queue, signal) = &*iterator;
                loop {
                    let mut lock = signal
                        .wait_while(queue.lock().expect("save mutex"), |q| {
                            q.latest.is_empty() && !q.closing
                        })
                        .expect("save mutex");
                    let pending = std::mem::take(&mut lock.latest);
                    let done = lock.closing;
                    drop(lock);
                    for (key, sections) in pending {
                        if let Err(e) = write(&dir, key, sections) {
                            super::info(format_args!("XR arena save failed: {e:#}"));
                        }
                    }
                    if done {
                        break;
                    }
                }
            })?;
        Ok(Self {
            queue,
            task: Some(task),
            _exclusive: exclusive,
        })
    }

    pub(crate) fn enqueue(&self, key: ChunkPos, sections: Sections) {
        let (queue, signal) = &*self.queue;
        queue
            .lock()
            .expect("save mutex")
            .latest
            .insert(key, sections);
        signal.notify_one();
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let (queue, signal) = &*self.queue;
        queue.lock().expect("save mutex").closing = true;
        signal.notify_one();
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn horizon_anvil_round_trip_survives_restart_at_signed_chunk_boundaries() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-xr-chunks-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let points = [[-1, -1, 0], [0, -1, -1], [-1, -1, -1], [0, -1, 0]];
        let mut grid = Grid::new();
        let w = Writer::start(dir.clone()).unwrap();
        for p in points {
            grid.set(p, Some(0)).unwrap();
            let [x, _, z] = p;
            grid.set([x, 0, z], Some(3)).unwrap();
            let (key, chunk) = grid.snapshot(p).unwrap();
            w.enqueue(key, chunk);
        }
        drop(w);
        assert!(dir.join("r.-1.-1.mca").exists());
        assert!(dir.join("r.0.0.mca").exists());
        let mut loaded = Grid::new();
        loaded.load(&dir).unwrap();
        for [x, _, z] in points {
            assert_eq!(loaded.get([x, -1, z]), Some(0));
            assert_eq!(loaded.get([x, 0, z]), Some(3));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
