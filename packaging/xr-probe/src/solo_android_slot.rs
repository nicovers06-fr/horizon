//! Skip only the exact empty first-world placeholder left by an older Android
//! build. Never rename, reset, or use another slot for a real or damaged save.
use std::{fs, io, path::Path};

const ORIGINAL: &str = "fixture";
const AFTER_EMPTY_LOCK: &str = "fixture-android-recovery";

pub(crate) fn folder(private_root: &Path) -> io::Result<&'static str> {
    let saves = private_root.join("saves");
    let original = saves.join(ORIGINAL);
    // Let SoloPaths handle malformed parents, symlinks, and ordinary worlds.
    if !fs::symlink_metadata(&saves).is_ok_and(|meta| meta.is_dir())
        || !fs::symlink_metadata(&original).is_ok_and(|meta| meta.is_dir())
    {
        return Ok(ORIGINAL);
    }
    let mut entries = fs::read_dir(&original)?;
    let Some(lock) = entries.next().transpose()? else {
        return Ok(ORIGINAL);
    };
    if lock.file_name() == "session.lock"
        && fs::symlink_metadata(lock.path()).is_ok_and(|meta| meta.is_file() && meta.len() == 0)
        && entries.next().transpose()?.is_none()
    {
        return Ok(AFTER_EMPTY_LOCK);
    }
    Ok(ORIGINAL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Temp(PathBuf);
    impl Temp {
        fn create() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "horizon-solo-slot-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn moves_selection_not_files_when_the_old_build_left_only_a_blank_lock() {
        let temp = Temp::create();
        assert_eq!(folder(&temp.0).unwrap(), ORIGINAL);
        let empty = temp.0.join("saves").join(ORIGINAL);
        fs::create_dir_all(&empty).unwrap();
        let lock = empty.join("session.lock");
        fs::write(&lock, []).unwrap();
        for _ in 0..2 {
            assert_eq!(folder(&temp.0).unwrap(), AFTER_EMPTY_LOCK);
            assert_eq!(fs::read(&lock).unwrap(), b"");
        }
    }

    #[test]
    fn never_redirects_a_world_with_any_data_or_a_symlink() {
        let temp = Temp::create();
        let original = temp.0.join("saves").join(ORIGINAL);
        fs::create_dir_all(&original).unwrap();
        let lock = original.join("session.lock");
        fs::write(&lock, b"\x26\x03").unwrap();
        assert_eq!(folder(&temp.0).unwrap(), ORIGINAL);
        fs::write(&lock, []).unwrap();
        let level = original.join("level.dat");
        fs::write(&level, b"old bytes").unwrap();
        assert_eq!(folder(&temp.0).unwrap(), ORIGINAL);
        assert_eq!(fs::read(&level).unwrap(), b"old bytes");
        fs::remove_file(level).unwrap();
        fs::remove_file(&lock).unwrap();
        let outside = temp.0.join("outside");
        fs::write(&outside, []).unwrap();
        std::os::unix::fs::symlink(&outside, lock).unwrap();
        assert_eq!(folder(&temp.0).unwrap(), ORIGINAL);
    }
}
