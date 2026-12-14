//! Read-only preview of a bounded patch of a modern Overworld Anvil save.
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    ops::RangeInclusive,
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

const AIR: u16 = u16::MAX;
// A nine-tile window is bounded to 20.8 MB of final terrain vertices.
const MAX_TILE_QUADS: usize = 16_000;

#[derive(Debug)]
pub(crate) struct Patch {
    min: [i32; 3],
    size: [usize; 3],
    cells: Box<[u16]>,
}

impl Patch {
    pub(crate) fn get(&self, cell: [i32; 3]) -> Option<u16> {
        let material = self.cells[self.index(cell)?];
        (material != AIR).then_some(material)
    }

    fn index(&self, cell: [i32; 3]) -> Option<usize> {
        let local =
            std::array::from_fn::<_, 3, _>(|axis| cell[axis].abs_diff(self.min[axis]) as usize);
        (0..3)
            .all(|axis| cell[axis] >= self.min[axis] && local[axis] < self.size[axis])
            .then(|| (local[1] * self.size[2] + local[2]) * self.size[0] + local[0])
    }

    #[cfg(feature = "horizon-solo-wire")]
    pub(crate) fn from_server_section(cells: Vec<Option<u16>>) -> Result<Self> {
        ensure!(cells.len() == 4096, "expected one full block section");
        let patch = Self {
            min: [0; 3],
            size: [16; 3],
            cells: cells
                .into_iter()
                .map(|value| value.unwrap_or(AIR))
                .collect(),
        };
        patch.check_mesh_budget()?;
        Ok(patch)
    }

    #[cfg(feature = "horizon-solo-wire")]
    pub(crate) fn apply_server_block(
        &mut self,
        cell: [i32; 3],
        value: Option<u16>,
    ) -> Result<bool> {
        let index = self
            .index(cell)
            .context("update outside replicated section")?;
        let next = value.unwrap_or(AIR);
        if self.cells[index] == next {
            return Ok(false);
        }
        let old = std::mem::replace(&mut self.cells[index], next);
        if let Err(error) = self.check_mesh_budget() {
            self.cells[index] = old;
            return Err(error);
        }
        Ok(true)
    }

    pub(crate) fn check_edit_budget(mut self, cell: [i32; 3], place: bool) -> Result<()> {
        let index = self.index(cell).context("edit outside decoded patch")?;
        self.cells[index] = if place { 3 } else { AIR };
        self.check_mesh_budget()
    }

    fn check_mesh_budget(&self) -> Result<()> {
        use crate::preview_shapes::{mask, solid};
        let [w, _, d] = self.size;
        let mut faces = 0;
        for (i, &material) in self.cells.iter().enumerate() {
            if material == AIR {
                continue;
            }
            let cell = [i % w, i / (w * d), (i / w) % d];
            let base =
                std::array::from_fn::<_, 3, _>(|axis| (self.min[axis] + cell[axis] as i32) * 2);
            let block = |p| self.get(p);
            for bit in 0..8 {
                if mask(material) & (1 << bit) == 0 {
                    continue;
                }
                let [x, y, z] = [
                    base[0] + (bit & 1),
                    base[1] + (bit >> 2),
                    base[2] + ((bit >> 1) & 1),
                ];
                for p in [
                    [x - 1, y, z],
                    [x + 1, y, z],
                    [x, y - 1, z],
                    [x, y + 1, z],
                    [x, y, z - 1],
                    [x, y, z + 1],
                ] {
                    faces += usize::from(!solid(p, block));
                }
                // Outside the tile was treated as air, so seams cannot increase this estimate.
                ensure!(
                    faces <= MAX_TILE_QUADS,
                    "preview tile exceeds the terrain mesh budget"
                );
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn open(world: &Path) -> Result<Option<Self>> {
        DiskPreview::open(world)?
            .map(|source| source.patch())
            .transpose()
    }

    pub(crate) fn bundled_tile([x, z]: [i32; 2]) -> Result<Self> {
        Self::from_chunks(
            [0, 64, 0],
            x * 16..=x * 16 + 15,
            Y,
            z * 16..=z * 16 + 15,
            |key| {
                let bytes = bundled_sample::chunk(key.x, key.z)
                    .or_else(|| crate::bundled_sides::chunk(key.x, key.z))
                    .context("missing bundled terrain chunk")?;
                Ok(ChunkRecord {
                    compression: Compression::Zlib,
                    compressed: bytes.to_vec(),
                    timestamp: 0,
                })
            },
        )
    }

    pub(crate) fn generated_tile([cx, cz]: [i32; 2]) -> Self {
        let min = [cx * 16, *Y.start(), cz * 16];
        let size = [16, Y.count(), 16];
        let mut patch = Self {
            min,
            size,
            cells: vec![AIR; size.iter().product()].into_boxed_slice(),
        };
        for x in min[0]..min[0] + 16 {
            for z in min[2]..min[2] + 16 {
                let half = crate::preview_generation::surface(x, z);
                for y in Y {
                    if let Some(material) = crate::preview_generation::material(x, y, z, half) {
                        let i = patch.index([x, y, z]).expect("in generated tile");
                        patch.cells[i] = material;
                    }
                }
            }
        }
        patch
    }

    fn from_chunks(
        [ox, oy, oz]: [i32; 3],
        xs: RangeInclusive<i32>,
        ys: RangeInclusive<i32>,
        zs: RangeInclusive<i32>,
        mut record: impl FnMut(ChunkPos) -> Result<ChunkRecord>,
    ) -> Result<Self> {
        ensure!(
            (-29_999_980..=29_999_980).contains(&ox)
                && (-29_999_980..=29_999_980).contains(&oz)
                && (-64..=319).contains(&oy)
                && oy + *ys.start() + 1 >= -64
                && oy + *ys.end() < 319,
            "preview coordinates outside Overworld bounds"
        );

        let min = [*xs.start(), *ys.start(), *zs.start()];
        let size = [xs.clone().count(), ys.clone().count(), zs.clone().count()];
        let mut patch = Self {
            min,
            size,
            cells: vec![AIR; size.iter().product()].into_boxed_slice(),
        };
        let local = |x: i32, y: i32, z: i32| BlockPos::new(ox + x, oy + y + 1, oz + z);
        let first = local(*xs.start(), *ys.start(), *zs.start());
        let last = local(*xs.end(), *ys.end(), *zs.end());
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
                let tile_x = (*xs.start()).max(cx * 16 - ox)..=(*xs.end()).min(cx * 16 + 15 - ox);
                let tile_z = (*zs.start()).max(cz * 16 - oz)..=(*zs.end()).min(cz * 16 + 15 - oz);
                for x in tile_x {
                    for z in tile_z.clone() {
                        for y in ys.clone() {
                            let p = local(x, y, z);
                            let Some(section) = decoded.get(&p.section().y) else {
                                continue;
                            };
                            if let Some(value) =
                                preview_registry::material(section.get(p.section_index())?)
                            {
                                let index = patch.index([x, y, z]).expect("in tile");
                                patch.cells[index] = value;
                            }
                        }
                    }
                }
            }
        }
        if ys != Y {
            patch.check_mesh_budget()?;
        }
        Ok(patch)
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
    pub(crate) io: std::sync::Arc<std::sync::Mutex<()>>,
    pub(crate) rows: Option<i32>,
    pub(crate) grid: Option<[i32; 2]>,
    pub(crate) height: RangeInclusive<i32>,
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
        let (base, height) = match coords.as_slice() {
            [_, _, _, _, _, lo @ -24..=-1, hi @ 4..=30] if hi - lo < 32 => {
                (&coords[..5], *lo..=*hi)
            }
            _ => (coords.as_slice(), Y),
        };
        let (origin, rows, grid) = match base {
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
                "origin.txt needs X Y Z ground coordinates followed by optional 2–64 rows or odd grid width/depth (3–9) and optional minimum/maximum local height"
            ),
        };
        Ok(Some(Self {
            world: world.into(),
            origin,
            io: Default::default(),
            rows,
            grid,
            height,
        }))
    }

    pub(crate) fn editable_block(&self, [x, y, z]: [i32; 3]) -> Option<BlockPos> {
        let (xs, zs) = if let Some([rx, rz]) = self.grid {
            (-16 * rx..=16 * rx + 15, -16 * rz..=16 * rz + 15)
        } else if let Some(rows) = self.rows {
            (X, 16 * (1 - rows)..=*Z.end())
        } else {
            (X, Z)
        };
        if !xs.contains(&x)
            || !zs.contains(&z)
            || !self.height.contains(&y)
            || y < 0
            || ((-1..=0).contains(&x) && (-1..=0).contains(&z) && y <= 2)
        {
            return None;
        }
        let [ox, oy, oz] = self.origin;
        let y = oy.checked_add(y)?.checked_add(1)?;
        (-64..=319)
            .contains(&y)
            .then_some(BlockPos::new(ox.checked_add(x)?, y, oz.checked_add(z)?))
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
        let _read_guard = self
            .io
            .lock()
            .map_err(|_| anyhow::anyhow!("preview I/O lock poisoned"))?;
        let mut regions = HashMap::new();
        let dir = self.world.join("region");
        Patch::from_chunks(self.origin, xs, self.height.clone(), zs, |key| {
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
            self.write_sections(x, z, [(4, section)])
        }

        fn write_sections(
            &self,
            x: i32,
            z: i32,
            sections: impl IntoIterator<Item = (i8, PalettedContainer)>,
        ) -> std::path::PathBuf {
            let sections = sections
                .into_iter()
                .map(|(y, section)| {
                    Tag::compound([("Y", Tag::Byte(y)), ("block_states", section.to_nbt())])
                })
                .collect();
            let root = NamedTag {
                name: "".into(),
                tag: Tag::compound([
                    ("DataVersion", Tag::Int(DATA_VERSION)),
                    ("xPos", Tag::Int(x)),
                    ("zPos", Tag::Int(z)),
                    ("sections", Tag::List(sections)),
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
    fn relief_mesh_and_walking_cross_sections_on_both_sides_of_spawn() {
        use crate::world::{Arena, Player};
        use glam::{Vec2, Vec3};
        let fixture = Fixture::new();
        fs::write(fixture.0.join("origin.txt"), "0 64 0 3 3 -8 20").unwrap();
        let state = |name| Tag::compound([("Name", Tag::String(JavaString::from(name)))]);
        let slab = Tag::compound([
            ("Name", Tag::String("minecraft:stone_slab".into())),
            (
                "Properties",
                Tag::compound([
                    ("type", Tag::String("bottom".into())),
                    ("waterlogged", Tag::String("false".into())),
                ]),
            ),
        ]);
        for cx in [-1, 0] {
            for cz in [-1, 0] {
                let sections = (3..=5).map(|sy| {
                    let mut section =
                        PalettedContainer::uniform(state("minecraft:air"), 4096, 4).unwrap();
                    for i in 0..4096 {
                        let x = cx * 16 + (i & 15) as i32;
                        let z = cz * 16 + ((i >> 4) & 15) as i32;
                        let y = i32::from(sy) * 16 + (i >> 8) as i32 - 65;
                        let half = -(((-z - 1).max(0) / 2).min(4));
                        let floor = half.div_euclid(2);
                        let block = if (-8..floor).contains(&y)
                            || (x == 3 && z == -10 && (floor..=17).contains(&y))
                        {
                            Some(state("minecraft:stone"))
                        } else if y == floor && half.rem_euclid(2) == 1 {
                            Some(slab.clone())
                        } else {
                            None
                        };
                        if let Some(block) = block {
                            section.set(i, block).unwrap();
                        }
                    }
                    (sy, section)
                });
                fixture.write_sections(cx, cz, sections);
            }
        }
        let mut scene = Arena::default();
        assert!(scene.load_preview(&fixture.0).unwrap());
        let bytes = scene.mesh();
        let vertices: &[horizon_assets::terrain_vertex::TerrainVertex] =
            bytemuck::cast_slice(&bytes);
        assert!(vertices.iter().any(|v| v.pos[1] > 10.));
        assert!(vertices.iter().any(|v| v.pos[1] < -4.));
        let mut player = Player::default();
        for i in 0..160 {
            player.tick(
                &scene,
                Vec3::ZERO,
                Vec3::NEG_Z,
                [Vec2::Y, Vec2::ZERO],
                i * 30_000_000,
                false,
            );
        }
        let valley = player.transform().transform_point3(Vec3::ZERO);
        assert!(
            valley.z < -5. && (-1.25..=-1.23).contains(&valley.y),
            "{valley:?}"
        );
        for i in 160..335 {
            player.tick(
                &scene,
                Vec3::ZERO,
                Vec3::NEG_Z,
                [Vec2::NEG_Y, Vec2::ZERO],
                i * 30_000_000,
                false,
            );
        }
        let plateau = player.transform().transform_point3(Vec3::ZERO);
        assert!(plateau.z > -1. && plateau.y.abs() < 0.01, "{plateau:?}");
    }

    #[test]
    fn relief_rejects_excessive_height_and_pathological_mesh() {
        let f = Fixture::new();
        for marker in ["0 64 0 3 3 -24 20", "0 64 0 3 3 0 20", "0 64 0 3 3 -8 31"] {
            fs::write(f.0.join("origin.txt"), marker).unwrap();
            assert!(DiskPreview::open(&f.0).is_err());
        }
        let size = [16, 32, 16];
        let mut p = Patch {
            min: [0; 3],
            size,
            cells: vec![AIR; size.iter().product()].into_boxed_slice(),
        };
        for x in 0..16 {
            for y in 0..32 {
                for z in 0..16 {
                    if (x + y + z) % 2 == 0 {
                        let i = p.index([x, y, z]).unwrap();
                        p.cells[i] = 3;
                    }
                }
            }
        }
        assert!(p.check_mesh_budget().is_err());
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
