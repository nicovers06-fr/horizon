//! Private save for the generated demo only. Never opens Anvil region files.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use crate::{
    preview_shapes::{
        OAK_SLAB_BOTTOM, OAK_SLAB_DOUBLE, OAK_SLAB_TOP, SLAB_BOTTOM, SLAB_TOP, STONE_SLAB_DOUBLE,
    },
    private_save,
};
use anyhow::{Context, Result, ensure};

pub(crate) type Edits = BTreeMap<[i32; 3], Option<u16>>;
pub(crate) const MAX_EDITS: usize = 8192;
const V1: &[u8; 8] = b"HZDEMO01";
const V2: &[u8; 8] = b"HZDEMO02";
const V3: &[u8; 8] = b"HZDEMO03";
const V4: &[u8; 8] = b"HZDEMO04";
const V5: &[u8; 8] = b"HZDEMO05";
const V6: &[u8; 8] = b"HZDEMO06";
const V7: &[u8; 8] = b"HZDEMO07";
const HEADER: usize = V1.len() + 4;
// Keep the original file path; the header identifies its encoding.
const RECORD: usize = 13;
const MAX_SIZE: usize = HEADER + MAX_EDITS * RECORD;
const FILE: &str = "edits-v1.bin";
const TEMP: &str = "edits-v1.tmp";

pub(crate) struct Store {
    dir: PathBuf,
    _lock: File,
}

impl Store {
    pub(crate) fn open(arena_regions: &Path) -> Result<(Self, Edits)> {
        let root = arena_regions.parent().context("missing XR data parent")?;
        let dir = root.join("generated-demo");
        let lock = private_save::lock(&dir, "edits.lock")?;
        let edits = match File::open(dir.join(FILE)) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_SIZE as u64 + 1).read_to_end(&mut bytes)?;
                decode(&bytes)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Edits::new(),
            Err(e) => return Err(e.into()),
        };
        Ok((Self { dir, _lock: lock }, edits))
    }

    /// Sync the replacement first. An interruption before rename leaves the last
    /// committed save intact, even when Android stops the process without Drop.
    pub(crate) fn commit(&self, edits: &Edits) -> Result<()> {
        ensure!(edits.len() <= MAX_EDITS, "too many generated demo edits");
        let mut bytes = Vec::with_capacity(HEADER + edits.len() * RECORD);
        use crate::preview_registry::{
            CRAFTING_TABLE, EXTRA_MATERIALS, LOG_X, LOG_Y, LOG_Z, OAK_PLANKS,
        };
        let uses_extra = edits
            .values()
            .flatten()
            .any(|id| EXTRA_MATERIALS.contains(id));
        bytes.extend_from_slice(
            if edits
                .values()
                .flatten()
                .any(|id| matches!(*id, OAK_SLAB_DOUBLE | STONE_SLAB_DOUBLE))
            {
                V7
            } else if edits
                .values()
                .flatten()
                .any(|id| matches!(*id, SLAB_BOTTOM | SLAB_TOP))
            {
                V6
            } else if edits
                .values()
                .flatten()
                .any(|id| matches!(*id, OAK_SLAB_BOTTOM | OAK_SLAB_TOP))
            {
                V5
            } else if edits.values().any(|&v| v == Some(CRAFTING_TABLE)) {
                V4
            } else if uses_extra {
                V3
            } else {
                V2
            },
        );
        bytes.extend_from_slice(&(edits.len() as u32).to_le_bytes());
        for (position, material) in edits {
            for axis in position {
                bytes.extend_from_slice(&axis.to_le_bytes());
            }
            bytes.push(match material {
                None => 0,
                Some(3) => 1,
                Some(2) => 2,
                Some(0) => 3,
                Some(LOG_Y) => 4,
                Some(LOG_X) => 5,
                Some(LOG_Z) => 6,
                Some(OAK_PLANKS) => 7,
                Some(CRAFTING_TABLE) => 8,
                Some(OAK_SLAB_BOTTOM) => 9,
                Some(OAK_SLAB_TOP) => 10,
                Some(SLAB_BOTTOM) => 11,
                Some(SLAB_TOP) => 12,
                Some(OAK_SLAB_DOUBLE) => 13,
                Some(STONE_SLAB_DOUBLE) => 14,
                _ => anyhow::bail!("unsupported generated demo edit material"),
            });
        }
        private_save::write(&self.dir, FILE, TEMP, &bytes)
    }
}

fn decode(bytes: &[u8]) -> Result<Edits> {
    ensure!(
        (HEADER..=MAX_SIZE).contains(&bytes.len())
            && (bytes.starts_with(V1)
                || bytes.starts_with(V2)
                || bytes.starts_with(V3)
                || bytes.starts_with(V4)
                || bytes.starts_with(V5)
                || bytes.starts_with(V6)
                || bytes.starts_with(V7)),
        "unknown or oversized generated demo save"
    );
    use crate::preview_registry::{CRAFTING_TABLE, LOG_X, LOG_Y, LOG_Z, OAK_PLANKS};
    let v7 = bytes.starts_with(V7);
    let v6 = v7 || bytes.starts_with(V6);
    let v5 = v6 || bytes.starts_with(V5);
    let v4 = v5 || bytes.starts_with(V4);
    let v3 = v4 || bytes.starts_with(V3);
    let v2_or_later = v3 || bytes.starts_with(V2);
    let count = u32::from_le_bytes(bytes[8..HEADER].try_into()?) as usize;
    ensure!(
        count <= MAX_EDITS && bytes.len() == HEADER + count * RECORD,
        "truncated or malformed generated demo save"
    );
    let mut edits = Edits::new();
    for row in bytes[HEADER..].chunks_exact(RECORD) {
        let axis = |i| i32::from_le_bytes(row[i..i + 4].try_into().expect("fixed record"));
        let [x, y, z] = [axis(0), axis(4), axis(8)];
        let bound = 16 * crate::preview_stream::GENERATED_BOUND;
        ensure!(
            (-bound..bound).contains(&x)
                && (-bound..bound).contains(&z)
                && (0..=*crate::world::Y.end()).contains(&y),
            "generated demo edit outside world bounds"
        );
        let value = match row[12] {
            0 => None,
            1 => Some(3),
            2 if v2_or_later => Some(2),
            3 if v2_or_later => Some(0),
            4 if v3 => Some(LOG_Y),
            5 if v3 => Some(LOG_X),
            6 if v3 => Some(LOG_Z),
            7 if v3 => Some(OAK_PLANKS),
            8 if v4 => Some(CRAFTING_TABLE),
            9 if v5 => Some(OAK_SLAB_BOTTOM),
            10 if v5 => Some(OAK_SLAB_TOP),
            11 if v6 => Some(SLAB_BOTTOM),
            12 if v6 => Some(SLAB_TOP),
            13 if v7 => Some(OAK_SLAB_DOUBLE),
            14 if v7 => Some(STONE_SLAB_DOUBLE),
            _ => anyhow::bail!("unknown generated demo edit material"),
        };
        ensure!(
            edits.insert([x, y, z], value).is_none(),
            "duplicate generated demo edit"
        );
    }
    Ok(edits)
}

#[cfg(test)]
mod tests {
    #[test]
    fn slab_halves_and_older_materials_round_trip_together() {
        use super::*;
        let root = std::env::temp_dir().join(format!(
            "horizon-xr-slab-save-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let regions = root.join("region");
        let (store, _) = Store::open(&regions).unwrap();
        let edits = Edits::from([
            ([0, 0, 0], Some(3)),
            ([1, 0, 0], Some(crate::preview_registry::CRAFTING_TABLE)),
            ([2, 0, 0], Some(OAK_SLAB_BOTTOM)),
            ([3, 0, 0], Some(OAK_SLAB_TOP)),
            ([4, 0, 0], Some(SLAB_BOTTOM)),
            ([5, 0, 0], Some(SLAB_TOP)),
        ]);
        store.commit(&edits).unwrap();
        drop(store);
        let (store, reloaded) = Store::open(&regions).unwrap();
        assert_eq!(edits, reloaded);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_old_stone_and_air_without_reinterpreting_coordinates() {
        let v1 = b"HZDEMO01\x02\0\0\0\xff\xff\xff\xff\0\0\0\0\x05\0\0\0\x01\x03\0\0\0\x01\0\0\0\xfe\xff\xff\xff\0";
        let edits = super::decode(v1).unwrap();
        assert_eq!(edits.get(&[-1, 0, 5]), Some(&Some(3)));
        assert_eq!(edits.get(&[3, 1, -2]), Some(&None));
    }
}
