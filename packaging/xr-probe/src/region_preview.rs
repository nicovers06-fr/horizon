//! Read-only preview of a bounded patch of a modern Overworld Anvil save.
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use horizon_core::{
    nbt::{Limits, Tag},
    position::{BlockPos, ChunkPos},
};
use horizon_world::{
    chunk::ChunkData,
    compression::Compression,
    region::{ChunkRecord, RegionFile},
};

use crate::{
    bundled_sample, preview_registry,
    world::{X, Y, Z},
};

const MAX_CHUNK_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Patch(HashMap<[i32; 3], u16>);

impl Patch {
    pub(crate) fn get(&self, cell: [i32; 3]) -> Option<u16> {
        self.0.get(&cell).copied()
    }

    #[cfg(test)]
    pub(crate) fn open(world: &Path) -> Result<Option<Self>> {
        DiskPreview::open(world)?
            .map(|source| source.patch())
            .transpose()
    }

    pub(crate) fn bundled_row(row: i32) -> Result<Self> {
        Self::from_chunks([0, 64, 0], X, row * 16..=(row * 16 + 15).min(3), |key| {
            let bytes =
                bundled_sample::chunk(key.x, key.z).context("missing bundled terrain chunk")?;
            Ok(ChunkRecord {
                compression: Compression::Zlib,
                compressed: bytes.to_vec(),
                timestamp: 0,
            })
        })
    }

    fn from_chunks(
        [ox, oy, oz]: [i32; 3],
        xs: std::ops::RangeInclusive<i32>,
        zs: std::ops::RangeInclusive<i32>,
        mut record: impl FnMut(ChunkPos) -> Result<ChunkRecord>,
    ) -> Result<Self> {
        ensure!(
            (-29_999_980..=29_999_980).contains(&ox)
                && (-29_999_980..=29_999_980).contains(&oz)
                && (-64..=314).contains(&oy),
            "preview coordinates outside Overworld bounds"
        );

        let mut cells = HashMap::new();
        let local = |x: i32, y: i32, z: i32| BlockPos::new(ox + x, oy + y + 1, oz + z);
        let first = local(*xs.start(), *Y.start(), *zs.start());
        let last = local(*xs.end(), *Y.end(), *zs.end());
        for cx in first.chunk().x..=last.chunk().x {
            for cz in first.chunk().z..=last.chunk().z {
                let key = ChunkPos::new(cx, cz);
                let root = record(key)?.nbt(Limits {
                    max_bytes: MAX_CHUNK_BYTES,
                    max_nodes: 100_000,
                    max_depth: 64,
                })?;
                ensure!(
                    root.tag.get("xPos") == Some(&Tag::Int(cx))
                        && root.tag.get("zPos") == Some(&Tag::Int(cz))
                        && root.tag.get("HorizonXRFormat").is_none(),
                    "chunk position mismatch or private XR arena save"
                );
                let data = ChunkData::new(root)?;
                let Some(Tag::List(sections)) = data.root().tag.get("sections") else {
                    unreachable!("ChunkData normalizes sections");
                };

                // Missing block-state sections have the normal Anvil air default.
                let mut decoded = HashMap::new();
                for s in sections {
                    let Some(Tag::Byte(y)) = s.get("Y") else {
                        unreachable!("ChunkData validates section heights");
                    };
                    if (first.section().y..=last.section().y).contains(&i32::from(*y))
                        && let Some(states) = s.get("block_states")
                    {
                        decoded.insert(i32::from(*y), preview_registry::decode_section(states)?);
                    }
                }
                for x in xs.clone() {
                    for z in zs.clone() {
                        if local(x, 0, z).chunk() != key {
                            continue;
                        }
                        for y in Y {
                            let p = local(x, y, z);
                            let Some(section) = decoded.get(&p.section().y) else {
                                continue;
                            };
                            if let Some(value) =
                                preview_registry::material(section.get(p.section_index())?)
                            {
                                cells.insert([x, y, z], value);
                            }
                        }
                    }
                }
            }
        }
        Ok(Self(cells))
    }

    fn validate_spawn(self) -> Result<Self> {
        let patch = self;
        ensure!(
            patch.get([-1, -1, -1]).is_some()
                && patch.get([0, -1, -1]).is_some()
                && patch.get([-1, -1, 0]).is_some()
                && patch.get([0, -1, 0]).is_some()
                && [-1, 0].into_iter().all(|x| {
                    [-1, 0]
                        .into_iter()
                        .all(|z| (0..=2).all(|y| patch.get([x, y, z]).is_none()))
                }),
            "preview origin needs floor and clearance around the player"
        );
        Ok(patch)
    }
}

/// A preview points to a copy of the world's read-only region files.
#[derive(Clone)]
pub(crate) struct DiskPreview {
    world: std::path::PathBuf,
    origin: [i32; 3],
    pub(crate) rows: Option<i32>,
    pub(crate) grid: Option<[i32; 2]>,
}

impl DiskPreview {
    pub(crate) fn open(world: &Path) -> Result<Option<Self>> {
        let marker = world.join("origin.txt");
        let file = match fs::symlink_metadata(&marker) {
            Ok(meta) if meta.is_file() => File::open(marker)?,
            Ok(_) => anyhow::bail!("origin.txt must be a regular file"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let mut text = String::new();
        file.take(129).read_to_string(&mut text)?;
        ensure!(text.len() <= 128, "origin.txt is too long");
        let coords = text
            .split_whitespace()
            .map(str::parse::<i32>)
            .collect::<Result<Vec<_>, _>>()?;
        let (origin, rows, grid) = match coords.as_slice() {
            [x, y, z] => ([*x, *y, *z], None, None),
            [x, y, z, rows @ 2..=64] if *z >= -29_999_980 + (rows - 1) * 16 => {
                ([*x, *y, *z], Some(*rows), None)
            }
            [x, y, z, width @ (3 | 5 | 7 | 9), depth @ (3 | 5 | 7 | 9)]
                if (-29_999_900..=29_999_900).contains(x)
                    && (-29_999_900..=29_999_900).contains(z) =>
            {
                ([*x, *y, *z], None, Some([width / 2, depth / 2]))
            }
            _ => anyhow::bail!(
                "origin.txt needs X Y Z ground coordinates followed by optional 2–64 rows or odd grid width and depth (3–9)"
            ),
        };
        Ok(Some(Self {
            world: world.into(),
            origin,
            rows,
            grid,
        }))
    }

    pub(crate) fn patch(&self) -> Result<Patch> {
        self.decode(X, Z)?.validate_spawn()
    }

    pub(crate) fn row(&self, row: i32) -> Result<Patch> {
        self.decode(X, row * 16..=(row * 16 + 15).min(3))
    }

    pub(crate) fn tile(&self, [x, z]: [i32; 2]) -> Result<Patch> {
        self.decode(x * 16..=x * 16 + 15, z * 16..=z * 16 + 15)
    }

    fn decode(
        &self,
        xs: std::ops::RangeInclusive<i32>,
        zs: std::ops::RangeInclusive<i32>,
    ) -> Result<Patch> {
        let mut regions = HashMap::new();
        let dir = self.world.join("region");
        Patch::from_chunks(self.origin, xs, zs, |key| {
            let (cx, cz) = (key.x, key.z);
            let region = (cx >> 5, cz >> 5);
            let file = match regions.entry(region) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let path = dir.join(format!("r.{}.{}.mca", region.0, region.1));
                    let meta = fs::symlink_metadata(&path)
                        .with_context(|| format!("inspect region {}", path.display()))?;
                    ensure!(meta.is_file() && meta.len() >= 8192, "invalid Anvil file");
                    e.insert(RegionFile::open(&path)?)
                }
            };
            // Only inline chunk records are supported by this preview.
            let external = dir.join(format!("c.{cx}.{cz}.mcc"));
            ensure!(
                matches!(fs::symlink_metadata(external), Err(e) if e.kind() == io::ErrorKind::NotFound),
                "external chunk payloads are not supported"
            );
            file.read(key)?.context("missing preview chunk")
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use horizon_core::nbt::{JavaString, NamedTag};
    use horizon_world::{DATA_VERSION, chunk::PalettedContainer};

    pub(crate) struct Fixture(pub(crate) std::path::PathBuf);

    impl Fixture {
        pub(crate) fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static N: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "horizon-xr-preview-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        pub(crate) fn write(&self, x: i32, z: i32, raised: &str) -> std::path::PathBuf {
            let state = |name| Tag::compound([("Name", Tag::String(JavaString::from(name)))]);
            let mut section = PalettedContainer::uniform(state("minecraft:air"), 4096, 4).unwrap();
            for cell in 0..256 {
                section.set(cell, state("minecraft:grass_block")).unwrap();
            }
            if x == -1 && z == -1 {
                // In the negative column: (-3, 65, -7).
                section
                    .set((1 << 8) | (9 << 4) | 13, state(raised))
                    .unwrap();
            }
            let root = NamedTag {
                name: "".into(),
                tag: Tag::compound([
                    ("DataVersion", Tag::Int(DATA_VERSION)),
                    ("xPos", Tag::Int(x)),
                    ("zPos", Tag::Int(z)),
                    (
                        "sections",
                        Tag::List(vec![Tag::compound([
                            ("Y", Tag::Byte(4)),
                            ("block_states", section.to_nbt()),
                        ])]),
                    ),
                ]),
            };
            let key = ChunkPos::new(x, z);
            let record =
                ChunkRecord::from_nbt(&root, Compression::Zlib, 0, Limits::default()).unwrap();
            let path = self.0.join(format!("region/r.{}.{}.mca", x >> 5, z >> 5));
            let mut region = RegionFile::open_writable(&path, true).unwrap();
            region.write(key, &record).unwrap();
            region.sync().unwrap();
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn new_patch_reads_real_region_across_signed_boundaries_without_editing() {
        let f = Fixture::new();
        let mut arena = crate::world::Arena::default();
        assert!(!arena.load_preview(&f.0).unwrap());
        fs::write(f.0.join("origin.txt"), "0 64 0").unwrap();
        let mut files = vec![];
        for x in [-1, 0] {
            for z in [-1, 0] {
                let file = f.write(x, z, "minecraft:cobblestone");
                files.push((fs::read(&file).unwrap(), file));
            }
        }
        let patch = Patch::open(&f.0).unwrap().unwrap();
        assert_eq!(patch.get([-3, 0, -7]), Some(3));
        assert_eq!(patch.get([6, -1, 3]), Some(0));
        assert_eq!(patch.get([0, 0, 0]), None);
        let before = arena.mesh();
        assert!(arena.load_preview(&f.0).unwrap());
        let target = crate::world::Arena::center([-3, 0, -7]);
        let hit = arena
            .hit(target + glam::Vec3::Z, glam::Vec3::NEG_Z)
            .unwrap();
        assert!(!arena.edit(hit, false, glam::Vec3::ZERO));
        assert_ne!(arena.mesh(), before);
        for (original, path) in files {
            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn rejected_patch_does_not_replace_arena() {
        let f = Fixture::new();
        fs::write(f.0.join("origin.txt"), "0 64 0").unwrap();
        let mut arena = crate::world::Arena::default();
        let before = arena.mesh();
        assert!(arena.load_preview(&f.0).is_err());
        for x in [-1, 0] {
            for z in [-1, 0] {
                f.write(x, z, "minecraft:water");
            }
        }
        let err = arena.load_preview(&f.0).unwrap_err();
        assert!(err.to_string().contains("minecraft:water"));
        assert!(!arena.is_preview());
        assert_eq!(arena.mesh(), before);
    }
}
