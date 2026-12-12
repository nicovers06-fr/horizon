//! Storage-only bridge to the shared Horizon Anvil writer.
//! Only known preview states in an explicit new private checkout are editable.
use std::{
    fs::{self, DirBuilder, File},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use horizon_core::{
    nbt::{Limits, Tag},
    position::BlockPos,
};
use horizon_world::{
    chunk::{ChunkData, PalettedContainer},
    region::{ChunkRecord, RegionFile},
};

const MARKER: &str = "horizon-editable-copy-v1";
const REGION_LIMIT: u64 = 8 * 1024 * 1024;
const MAX_INLINE: usize = 255 * 4096 - 5;
const LIMITS: Limits = Limits {
    max_bytes: 1024 * 1024,
    max_nodes: 100_000,
    max_depth: 64,
};

pub(crate) struct CopyWorld {
    dir: PathBuf,
    source: crate::region_preview::DiskPreview,
    _lock: File,
}

impl CopyWorld {
    pub(crate) fn create(zip: &Path, dest: &Path) -> Result<()> {
        // Exclusively create a destination. No cleanup is allowed on existing worlds.
        DirBuilder::new()
            .mode(0o700)
            .create(dest)
            .context("create new editable-copy directory")?;
        let result = (|| {
            let import = crate::preview_zip::TempPreview::load(File::open(zip)?, dest)?;
            fs::rename(import.path(), dest.join("world"))?;
            let world = dest.join("world");
            for file in fs::read_dir(world.join("region"))? {
                File::open(file?.path())?.sync_all()?;
            }
            File::open(world.join("region"))?.sync_all()?;
            File::open(world.join("origin.txt"))?.sync_all()?;
            File::open(world)?.sync_all()?;
            crate::private_save::write(dest, MARKER, "copy-marker.tmp", b"v1\n")
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(dest);
        }
        result
    }

    pub(crate) fn open(dir: &Path) -> Result<Self> {
        ensure!(
            fs::symlink_metadata(dir)?.is_dir(),
            "expected a real copy directory"
        );
        let marker = dir.join(MARKER);
        let info =
            fs::symlink_metadata(&marker).context("only explicit editable copies can be opened")?;
        ensure!(
            info.is_file() && info.len() == 3 && fs::read(&marker)? == b"v1\n",
            "invalid editable-copy marker"
        );
        let world = dir.join("world");
        ensure!(
            fs::symlink_metadata(&world)?.is_dir(),
            "missing copied world"
        );
        let regions = world.join("region");
        ensure!(
            fs::symlink_metadata(&regions)?.is_dir(),
            "missing copied regions"
        );
        let lock = crate::private_save::lock(dir, "editable-copy.lock")?;
        let source =
            crate::region_preview::DiskPreview::open(&world)?.context("missing copied origin")?;
        Ok(Self {
            dir: regions,
            source,
            _lock: lock,
        })
    }

    pub(crate) fn block(&self, local @ [x, _, z]: [i32; 3]) -> Result<Option<u16>> {
        self.source
            .editable_block(local)
            .context("outside copied bounds or protected spawn")?;
        let patch = if self.source.grid.is_some() {
            self.source.tile([x.div_euclid(16), z.div_euclid(16)])?
        } else if self.source.rows.is_some() {
            self.source.row(z.div_euclid(16))?
        } else {
            self.source.patch()?
        };
        Ok(patch.get(local))
    }

    pub(crate) fn edit(&self, local: [i32; 3], place: bool) -> Result<()> {
        let block = self
            .source
            .editable_block(local)
            .context("outside copied bounds or protected spawn")?;
        let key = block.chunk();
        let file = self
            .dir
            .join(format!("r.{}.{}.mca", key.x >> 5, key.z >> 5));
        let meta = fs::symlink_metadata(&file)?;
        ensure!(
            meta.is_file() && meta.nlink() == 1 && (8192..=REGION_LIMIT).contains(&meta.len()),
            "copied region must be a regular, unlinked Anvil file"
        );
        let external = self.dir.join(format!("c.{}.{}.mcc", key.x, key.z));
        ensure!(
            matches!(fs::symlink_metadata(external), Err(e) if e.kind() == io::ErrorKind::NotFound),
            "external chunk payloads are unsupported"
        );
        let mut region = RegionFile::open_writable(file, false)?;
        let old = region.read(key)?.context("missing copied chunk")?;
        let root = old.nbt(LIMITS)?;
        ensure!(
            root.tag.get("xPos") == Some(&Tag::Int(key.x))
                && root.tag.get("zPos") == Some(&Tag::Int(key.z))
                && root.tag.get("HorizonXRFormat").is_none(),
            "not the expected Anvil chunk"
        );
        let mut root = ChunkData::new(root)?.into_nbt();
        edit_section(&mut root.tag, block, place)?;
        let changed = ChunkRecord::from_nbt(&root, old.compression, old.timestamp, LIMITS)?;
        ensure!(
            changed.compressed.len() <= MAX_INLINE,
            "edit would require an external chunk payload"
        );
        region.write(key, &changed)?;
        region.sync()?;
        Ok(())
    }
}

fn edit_section(root: &mut Tag, block: BlockPos, place: bool) -> Result<()> {
    let Some(Tag::List(sections)) = root.get_mut("sections") else {
        anyhow::bail!("missing block-state sections");
    };
    let section_y = i8::try_from(block.section().y)?;
    let container = sections
        .iter_mut()
        .find(|s| s.get("Y") == Some(&Tag::Byte(section_y)))
        .and_then(|s| s.get_mut("block_states"))
        .context("target section has no stored block states")?;
    let mut palette = PalettedContainer::from_nbt(container, 4096, 4)?;
    let index = block.section_index();
    let old = palette.get(index)?;
    // Preserve the actual file's palette representation, including Java NBT names.
    let (name, field) = if let Tag::String(name) = old {
        (name, None)
    } else {
        ["Name", "id"]
            .into_iter()
            .find_map(|field| match old.get(field) {
                Some(Tag::String(name)) => Some((name, Some(field))),
                _ => None,
            })
            .context("unknown copied block-state representation")?
    };
    let current = name.to_string().map_err(|e| anyhow::anyhow!("{e}"))?;
    let replacement = if place {
        ensure!(
            matches!(
                current.as_str(),
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            ),
            "stone can only be placed in air"
        );
        "minecraft:stone"
    } else {
        ensure!(
            current == "minecraft:stone",
            "this storage probe can only remove stone"
        );
        "minecraft:air"
    };
    let state = Tag::String(replacement.into());
    palette.set(
        index,
        field.map_or_else(
            || state.clone(),
            |field| Tag::compound([(field, state.clone())]),
        ),
    )?;
    *container = palette.to_nbt();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::nbt::JavaString;

    #[test]
    fn edit_preserves_old_palette_encoding_and_unrelated_nbt() {
        for name in ["Name", "id"] {
            let air = Tag::compound([(name, Tag::String("minecraft:air".into()))]);
            let mut section = PalettedContainer::uniform(air.clone(), 4096, 4)
                .unwrap()
                .to_nbt();
            let Tag::Compound(map) = &mut section else {
                unreachable!()
            };
            map.insert(JavaString::from("extra"), Tag::Int(17));
            let mut root = Tag::compound([
                ("keep", Tag::String("untouched".into())),
                (
                    "sections",
                    Tag::List(vec![Tag::compound([
                        ("Y", Tag::Byte(4)),
                        ("block_states", section),
                    ])]),
                ),
            ]);
            let target = BlockPos::new(-2, 65, -2);
            edit_section(&mut root, target, true).unwrap();
            let unchanged = root.clone();
            assert!(edit_section(&mut root, target, true).is_err());
            assert_eq!(root, unchanged);
            let Tag::List(sections) = root.get("sections").unwrap() else {
                unreachable!()
            };
            let section = sections[0].get("block_states").unwrap();
            let palette = PalettedContainer::from_nbt(section, 4096, 4).unwrap();
            assert_eq!(
                palette.get(target.section_index()).unwrap().get(name),
                Some(&Tag::String("minecraft:stone".into()))
            );
            assert_eq!(palette.get(target.section_index() + 1).unwrap(), &air);
            assert_eq!(section.get("extra"), Some(&Tag::Int(17)));
            assert_eq!(root.get("keep"), Some(&Tag::String("untouched".into())));
            edit_section(&mut root, target, false).unwrap();
        }
    }
}
