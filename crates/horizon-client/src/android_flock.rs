//! Android's Rust std File locks return Unsupported; preserve the same
//! open-file-description ownership using the kernel's BSD flock instead.
use rustix::{
    fs::{FlockOperation, flock},
    io::Errno,
};
use std::fs::{File, TryLockError};

fn apply(file: &File, op: FlockOperation) -> Result<(), Errno> {
    loop {
        match flock(file, op) {
            Err(Errno::INTR) => continue,
            result => return result,
        }
    }
}

pub(crate) fn shared(file: &File) -> std::io::Result<()> {
    Ok(apply(file, FlockOperation::LockShared)?)
}

pub(crate) fn exclusive(file: &File) -> Result<(), TryLockError> {
    apply(file, FlockOperation::NonBlockingLockExclusive).map_err(|error| {
        if error == Errno::WOULDBLOCK {
            TryLockError::WouldBlock
        } else {
            TryLockError::Error(error.into())
        }
    })
}

pub(crate) fn unlock(file: &File) -> std::io::Result<()> {
    Ok(apply(file, FlockOperation::Unlock)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn file_pair(suffix: &str) -> (PathBuf, File, File) {
        let path = std::env::temp_dir().join(format!(
            "horizon-android-flock-{}-{suffix}",
            std::process::id()
        ));
        let first = File::create_new(&path).unwrap();
        let other = fs::OpenOptions::new().write(true).open(&path).unwrap();
        (path, first, other)
    }

    #[test]
    fn exclusive_refuses_another_handle_and_explicit_unlock_releases_a_duplicate() {
        let (path, first, other) = file_pair("exclusive");
        exclusive(&first).unwrap();
        let held = first.try_clone().unwrap();
        assert!(matches!(exclusive(&other), Err(TryLockError::WouldBlock)));
        unlock(&first).unwrap();
        exclusive(&other).unwrap();
        drop((held, first, other));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn shared_readers_prevent_cache_pruning_until_the_last_reader_releases() {
        let (path, a, b) = file_pair("shared");
        let exclusive_handle = fs::OpenOptions::new().write(true).open(&path).unwrap();
        shared(&a).unwrap();
        shared(&b).unwrap();
        for reader in [a, b] {
            assert!(matches!(
                exclusive(&exclusive_handle),
                Err(TryLockError::WouldBlock)
            ));
            drop(reader);
        }
        exclusive(&exclusive_handle).unwrap();
        drop(exclusive_handle);
        fs::remove_file(path).unwrap();
    }
}
