//! Atomic private snapshots shared by the independent demo saves.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, Result};
use rustix::fs::{FlockOperation, flock};

pub(crate) fn lock(dir: &Path, lock_name: &str) -> Result<File> {
    fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(lock_name))?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)
        .map_err(io::Error::from)
        .context("lock private demo snapshot")?;
    Ok(lock)
}

pub(crate) fn write(dir: &Path, filename: &str, temp_name: &str, bytes: &[u8]) -> Result<()> {
    let directory = File::open(dir)?;
    let target = dir.join(filename);
    let temp = dir.join(temp_name);
    match fs::remove_file(&temp) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    let mut file = File::create_new(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temp, target)?;
    if let Err(error) = directory.sync_all() {
        // Rename has already committed the visible snapshot. Don't roll
        // memory back to an older state than the on-disk file.
        crate::info(format_args!(
            "Private snapshot directory sync failed: {error}"
        ));
    }
    Ok(())
}
