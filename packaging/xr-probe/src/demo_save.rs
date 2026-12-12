//! Private save for the generated demo only. Never opens Anvil region files.
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use rustix::fs::{FlockOperation, flock};

pub(crate) type Edits = BTreeMap<[i32; 3], Option<u16>>;
pub(crate) const MAX_EDITS: usize = 8192;
const V1: &[u8; 8] = b"HZDEMO01";
const V2: &[u8; 8] = b"HZDEMO02";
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
        fs::create_dir_all(&dir)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("edits.lock"))?;
        flock(&lock, FlockOperation::NonBlockingLockExclusive)
            .map_err(io::Error::from)
            .context("lock generated demo save")?;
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
        let dir = File::open(&self.dir)?;
        let target = self.dir.join(FILE);
        let temp = self.dir.join(TEMP);
        match fs::remove_file(&temp) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        let mut file = File::create_new(&temp)?;
        let mut bytes = Vec::with_capacity(HEADER + edits.len() * RECORD);
        bytes.extend_from_slice(V2);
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
                _ => anyhow::bail!("unsupported generated demo edit material"),
            });
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, target)?;
        if let Err(error) = dir.sync_all() {
            // Rename has already committed the visible snapshot. Don't roll
            // memory back to an older state than the on-disk file.
            crate::info(format_args!(
                "Generated demo directory sync failed: {error}"
            ));
        }
        Ok(())
    }
}

fn decode(bytes: &[u8]) -> Result<Edits> {
    ensure!(
        (HEADER..=MAX_SIZE).contains(&bytes.len())
            && (bytes.starts_with(V1) || bytes.starts_with(V2)),
        "unknown or oversized generated demo save"
    );
    let v2 = bytes.starts_with(V2);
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
            2 if v2 => Some(2),
            3 if v2 => Some(0),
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
    fn reads_old_stone_and_air_without_reinterpreting_coordinates() {
        let v1 = b"HZDEMO01\x02\0\0\0\xff\xff\xff\xff\0\0\0\0\x05\0\0\0\x01\x03\0\0\0\x01\0\0\0\xfe\xff\xff\xff\0";
        let edits = super::decode(v1).unwrap();
        assert_eq!(edits.get(&[-1, 0, 5]), Some(&Some(3)));
        assert_eq!(edits.get(&[3, 1, -2]), Some(&None));
    }
}
