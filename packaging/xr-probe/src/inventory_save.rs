//! On-device creative inventory. Does not read or write terrain or ZIP imports.
use crate::{build_palette::Block, private_save};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

const V1: &[u8; 8] = b"HZKIT001";
const V2: &[u8; 8] = b"HZKIT002";
const FILE: &str = "inventory.bin";
const TEMP: &str = "inventory.tmp";
const SIZE: usize = V1.len() + 1 + 9 + 27;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) hotbar: [Option<Block>; 9],
    pub(crate) storage: [Option<Block>; 27],
    pub(crate) active: usize,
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
        let has_wood = snapshot
            .hotbar
            .iter()
            .chain(&snapshot.storage)
            .any(|slot| matches!(slot, Some(Block::OakLog | Block::OakPlanks)));
        bytes[..V1.len()].copy_from_slice(if has_wood { V2 } else { V1 });
        bytes[V1.len()] = snapshot.active as u8;
        for (out, slot) in bytes[V1.len() + 1..]
            .iter_mut()
            .zip(snapshot.hotbar.into_iter().chain(snapshot.storage))
        {
            *out = match slot {
                None => 0,
                Some(Block::Stone) => 1,
                Some(Block::Dirt) => 2,
                Some(Block::Grass) => 3,
                Some(Block::OakLog) => 4,
                Some(Block::OakPlanks) => 5,
            };
        }
        private_save::write(&self.dir, FILE, TEMP, &bytes)
    }
}

fn decode(bytes: &[u8]) -> Result<Snapshot> {
    ensure!(
        bytes.len() == SIZE && (bytes.starts_with(V1) || bytes.starts_with(V2)),
        "unrecognised or truncated creative inventory"
    );
    let v2 = bytes.starts_with(V2);
    let active = usize::from(bytes[V1.len()]);
    ensure!(active < 9, "invalid active hotbar slot");
    let mut hotbar = [None; 9];
    let mut storage = [None; 27];
    for (out, &id) in hotbar
        .iter_mut()
        .chain(storage.iter_mut())
        .zip(&bytes[V1.len() + 1..])
    {
        *out = match id {
            0 => None,
            1 => Some(Block::Stone),
            2 => Some(Block::Dirt),
            3 => Some(Block::Grass),
            4 if v2 => Some(Block::OakLog),
            5 if v2 => Some(Block::OakPlanks),
            _ => anyhow::bail!("unknown creative inventory item"),
        };
    }
    Ok(Snapshot {
        hotbar,
        storage,
        active,
    })
}
