//! On-device creative inventory. Does not read or write terrain or ZIP imports.
use crate::{
    build_palette::Block,
    demo_crafting::{CAPACITY, Stack},
    private_save,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

const V1: &[u8; 8] = b"HZKIT001";
const V2: &[u8; 8] = b"HZKIT002";
const V3: &[u8; 8] = b"HZKIT003";
const V4: &[u8; 8] = b"HZKIT004";
const V5: &[u8; 8] = b"HZKIT005";
const V6: &[u8; 8] = b"HZKIT006";
const FILE: &str = "inventory.bin";
const TEMP: &str = "inventory.tmp";
const HEADER: usize = V1.len() + 1;
const OLD_SIZE: usize = HEADER + 9 + 27;
const V3_SIZE: usize = HEADER + 2 * (9 + 27 + 4);
const SIZE: usize = V3_SIZE + 2 * 9;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) hotbar: [Option<Stack>; 9],
    pub(crate) storage: [Option<Stack>; 27],
    pub(crate) active: usize,
    pub(crate) craft: [Option<Stack>; 4],
    pub(crate) bench: [Option<Stack>; 9],
}

pub(crate) struct Store {
    dir: PathBuf,
    _lock: File,
}

impl Store {
    pub(crate) fn open(arena_regions: &Path) -> Result<(Self, Option<Snapshot>)> {
        let root = arena_regions.parent().context("missing XR data parent")?;
        let dir = root.join("player-kit");
        let lock = private_save::lock(&dir, "inventory.lock")?;
        let snapshot = match File::open(dir.join(FILE)) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take((SIZE + 1) as u64).read_to_end(&mut bytes)?;
                Some(decode(&bytes)?)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok((Self { dir, _lock: lock }, snapshot))
    }

    pub(crate) fn commit(&self, snapshot: Snapshot) -> Result<()> {
        ensure!(snapshot.active < 9, "invalid active hotbar slot");
        let mut bytes = [0; SIZE];
        let slots = snapshot
            .hotbar
            .into_iter()
            .chain(snapshot.storage)
            .chain(snapshot.craft)
            .chain(snapshot.bench);
        let uses_slabs = slots
            .clone()
            .flatten()
            .any(|stack| stack.block == Block::OakSlab);
        let uses_stone_slabs = slots
            .clone()
            .flatten()
            .any(|stack| stack.block == Block::StoneSlab);
        bytes[..V1.len()].copy_from_slice(if uses_stone_slabs {
            V6
        } else if uses_slabs {
            V5
        } else {
            V4
        });
        bytes[V1.len()] = snapshot.active as u8;
        for (pair, slot) in bytes[HEADER..].chunks_exact_mut(2).zip(slots) {
            if let Some(stack) = slot {
                ensure!(
                    (1..=CAPACITY).contains(&stack.count),
                    "invalid creative stack count"
                );
                pair[0] = match stack.block {
                    Block::Stone => 1,
                    Block::Dirt => 2,
                    Block::Grass => 3,
                    Block::OakLog => 4,
                    Block::OakPlanks => 5,
                    Block::CraftingTable => 6,
                    Block::OakSlab => 7,
                    Block::StoneSlab => 8,
                };
                pair[1] = stack.count;
            }
        }
        private_save::write(&self.dir, FILE, TEMP, &bytes)
    }
}

fn decode(bytes: &[u8]) -> Result<Snapshot> {
    let v6 = bytes.starts_with(V6);
    let v5 = v6 || bytes.starts_with(V5);
    let v4 = v5 || bytes.starts_with(V4);
    let v3 = bytes.starts_with(V3);
    let v2 = bytes.starts_with(V2);
    ensure!(
        (v4 && bytes.len() == SIZE)
            || (v3 && bytes.len() == V3_SIZE)
            || ((v2 || bytes.starts_with(V1)) && bytes.len() == OLD_SIZE),
        "unrecognised or truncated creative inventory"
    );
    let active = usize::from(bytes[V1.len()]);
    ensure!(active < 9, "invalid active hotbar slot");
    let mut snapshot = Snapshot {
        hotbar: [None; 9],
        storage: [None; 27],
        craft: [None; 4],
        bench: [None; 9],
        active,
    };
    let stride = if v3 || v4 { 2 } else { 1 };
    for (out, pair) in snapshot
        .hotbar
        .iter_mut()
        .chain(snapshot.storage.iter_mut())
        .chain(snapshot.craft.iter_mut())
        .chain(snapshot.bench.iter_mut())
        .zip(bytes[HEADER..].chunks_exact(stride))
    {
        let id = pair[0];
        let count = if v3 || v4 { pair[1] } else { u8::from(id != 0) };
        let block = match id {
            0 if count == 0 => continue,
            1 => Block::Stone,
            2 => Block::Dirt,
            3 => Block::Grass,
            4 if v2 || v3 || v4 => Block::OakLog,
            5 if v2 || v3 || v4 => Block::OakPlanks,
            6 if v4 => Block::CraftingTable,
            7 if v5 => Block::OakSlab,
            8 if v6 => Block::StoneSlab,
            _ => anyhow::bail!("unknown creative inventory item"),
        };
        ensure!(
            (1..=CAPACITY).contains(&count),
            "invalid creative stack count"
        );
        *out = Some(Stack { block, count });
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v2_wood_loads_as_single_items_and_v3_rejects_bad_counts() {
        let mut v2 = [0; OLD_SIZE];
        v2[..8].copy_from_slice(b"HZKIT002");
        v2[9] = 4;
        v2[10] = 5;
        let old = decode(&v2).unwrap();
        assert_eq!(old.hotbar[0], Some(Stack::one(Block::OakLog)));
        assert_eq!(old.hotbar[1], Some(Stack::one(Block::OakPlanks)));
        assert_eq!(old.craft, [None; 4]);
        let mut invalid = [0; V3_SIZE];
        invalid[..8].copy_from_slice(b"HZKIT003");
        invalid[9] = 5;
        invalid[10] = 65;
        assert!(decode(&invalid).is_err());
    }
}
