//! Explicit filesystem inputs for an embedded solo host. Preflight is read-only;
//! the world reader and session lock still own validation and writes at startup.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct SessionLease(Arc<AtomicBool>);

impl SessionLease {
    pub(crate) fn acquire(active: &Arc<AtomicBool>) -> io::Result<Self> {
        active
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "a solo session is already running",
                )
            })?;
        Ok(Self(active.clone()))
    }
}

impl Drop for SessionLease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

const MANIFEST: &str = "horizon-resources.json";
const MANIFEST_LIMIT: u64 = 128 * 1024;

/// Paths resolved by the host before loading registries or starting a worker.
/// The caller provides a private, already staged save; this does not import it.
#[derive(Debug)]
pub struct SoloPaths {
    private_root: PathBuf,
    resources: PathBuf,
    world: PathBuf,
    cache: PathBuf,
}

impl SoloPaths {
    /// Resolve an existing world in `private_root/saves`. This intentionally
    /// does not accept a missing save or substitute the process directory.
    pub fn existing(resources: &Path, private_root: &Path, folder: &str) -> io::Result<Self> {
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        let mut components = Path::new(folder).components();
        if !matches!(
            (components.next(), components.next()),
            (Some(Component::Normal(name)), None) if name == folder
        ) {
            return Err(invalid("expected a single save folder name"));
        }
        if !resources.is_absolute() || !private_root.is_absolute() {
            return Err(invalid(
                "prepared resources and private root must be absolute",
            ));
        }
        let resources = resources.canonicalize()?;
        let root = private_root.canonicalize()?;
        let saves = root.join("saves");
        let world = saves.join(folder);
        let cache = root.join(".horizon-cache");
        for directory in [&saves, &world] {
            if !fs::symlink_metadata(directory)?.is_dir() {
                return Err(invalid("save path must not use a symbolic link"));
            }
        }
        match fs::symlink_metadata(&cache) {
            Ok(meta) if !meta.is_dir() => {
                return Err(invalid("cache path must be a directory, not a link"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if [&world, &cache]
            .iter()
            .any(|path| path.starts_with(&resources) || resources.starts_with(path))
        {
            return Err(invalid(
                "world, writable cache and prepared resources must be separate",
            ));
        }
        for file in [world.join("level.dat"), resources.join(MANIFEST)] {
            if !fs::symlink_metadata(file)?.is_file() {
                return Err(invalid(
                    "expected plain level data and prepared resource manifest",
                ));
            }
        }
        let mut manifest = Vec::new();
        File::open(resources.join(MANIFEST))?
            .take(MANIFEST_LIMIT + 1)
            .read_to_end(&mut manifest)?;
        if manifest.len() as u64 > MANIFEST_LIMIT {
            return Err(invalid("prepared resource manifest is too large"));
        }
        let manifest: serde_json::Value = serde_json::from_slice(&manifest)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if manifest["minecraft"].as_str() != Some(horizon_core::VANILLA_VERSION)
            || manifest["data_version"].as_i64()
                != Some(i64::from(horizon_core::version::DATA_VERSION))
        {
            return Err(invalid("prepared resources do not match this game version"));
        }
        Ok(Self {
            private_root: root,
            resources,
            world,
            cache,
        })
    }

    pub(crate) fn private_root(&self) -> &Path {
        &self.private_root
    }

    pub fn resources(&self) -> &Path {
        &self.resources
    }

    pub fn world(&self) -> &Path {
        &self.world
    }

    pub fn cache(&self) -> &Path {
        &self.cache
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_resolves_a_copy_and_refuses_other_versions_and_escaping_paths() {
        let temp = tempfile::tempdir().unwrap();
        let private = temp.path().join("app");
        let resources = private.join("resources");
        let world = private.join("saves/copy");
        fs::create_dir_all(&resources).unwrap();
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), b"preflight only").unwrap();
        let manifest = resources.join(MANIFEST);
        fs::write(
            &manifest,
            serde_json::to_vec(&serde_json::json!({
                "minecraft": horizon_core::VANILLA_VERSION,
                "data_version": horizon_core::version::DATA_VERSION,
            }))
            .unwrap(),
        )
        .unwrap();
        let paths = SoloPaths::existing(&resources, &private, "copy").unwrap();
        assert_eq!(paths.world(), world.canonicalize().unwrap());
        assert_eq!(paths.private_root(), private.canonicalize().unwrap());
        assert_eq!(paths.resources(), resources.canonicalize().unwrap());
        assert!(!paths.cache().exists());
        assert!(SoloPaths::existing(&resources, &private, "../copy").is_err());
        assert!(SoloPaths::existing(&resources, &private, "not-created").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&world, private.join("saves/link")).unwrap();
            assert!(SoloPaths::existing(&resources, &private, "link").is_err());
        }
        fs::write(manifest, b"{}").unwrap();
        assert!(SoloPaths::existing(&resources, &private, "copy").is_err());
        assert_eq!(
            fs::read(world.join("level.dat")).unwrap(),
            b"preflight only"
        );
    }

    #[test]
    fn only_one_session_may_hold_the_slot_and_it_can_reopen_after_stop() {
        let active = Arc::new(AtomicBool::new(false));
        let running = SessionLease::acquire(&active).unwrap();
        let competing = active.clone();
        assert!(
            std::thread::spawn(move || SessionLease::acquire(&competing).is_err())
                .join()
                .unwrap()
        );
        drop(running);
        assert!(SessionLease::acquire(&active).is_ok());
    }
}
