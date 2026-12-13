//! Private atomic staging shared by solo setup paths. A ready directory is
//! published only after the caller validates it. Scratch never travels with it.
use anyhow::{Context, Result, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) struct SoloSlot {
    scratch: PathBuf,
    ready: PathBuf,
    dest: PathBuf,
}

impl SoloSlot {
    pub(crate) fn new(app_private: &Path) -> Result<Self> {
        let root = app_private.canonicalize()?;
        let dest = root.join("horizon-solo");
        ensure!(
            matches!(fs::symlink_metadata(&dest), Err(e) if e.kind() == io::ErrorKind::NotFound),
            "a private solo slot already exists; it was not replaced"
        );
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|e| anyhow::anyhow!("{e}"))?;
        let scratch = root.join(format!(
            ".horizon-solo-stage-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&scratch)?;
        let slot = Self {
            ready: scratch.join("world"),
            scratch,
            dest,
        };
        fs::create_dir(&slot.ready)?;
        Ok(slot)
    }

    pub(crate) fn scratch(&self) -> &Path {
        &self.scratch
    }

    pub(crate) fn ready(&self) -> &Path {
        &self.ready
    }

    pub(crate) fn publish(self) -> Result<PathBuf> {
        ensure!(
            fs::symlink_metadata(self.ready())?.is_dir(),
            "private solo staging must be a plain directory"
        );
        renameat_with(CWD, self.ready(), CWD, &self.dest, RenameFlags::NOREPLACE)
            .context("publish private solo slot without replacing an existing save")?;
        Ok(self.dest.clone())
    }
}

impl Drop for SoloSlot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn root() -> Temp {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "horizon-solo-slot-test-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&path).unwrap();
        Temp(path)
    }

    #[test]
    fn dropping_setup_leaves_nothing_installed() {
        let root = root();
        let setup = SoloSlot::new(&root.0).unwrap();
        fs::write(setup.ready().join("partial"), b"incomplete resources").unwrap();
        drop(setup);
        assert!(fs::read_dir(&root.0).unwrap().next().is_none());
    }

    #[test]
    fn competing_install_cannot_overwrite_a_live_world() {
        let root = root();
        let first = SoloSlot::new(&root.0).unwrap();
        let second = SoloSlot::new(&root.0).unwrap();
        fs::write(first.ready().join("save"), b"keep").unwrap();
        fs::write(first.scratch().join("transient"), b"do not publish").unwrap();
        fs::write(second.ready().join("save"), b"discard").unwrap();
        let live = first.publish().unwrap();
        assert!(second.publish().is_err());
        assert_eq!(fs::read(live.join("save")).unwrap(), b"keep");
        assert!(!live.join("transient").exists());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
}
