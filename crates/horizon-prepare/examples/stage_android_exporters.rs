//! Stage a clean release's own exporter inputs for Android APK signing.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

const SOURCES: &str = "mods/horizon/src/test/java/dev/horizonlab/parity";
const SETTINGS: &str = "crates/horizon-prepare/src/exporters.rs";
const LOCK: &str = "research-lock.json";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn collect(
    root: &Path,
    relative: &Path,
    accept: fn(&Path) -> bool,
    out: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        match entry.file_type()? {
            kind if kind.is_dir() => collect(root, &path, accept, out)?,
            kind if kind.is_file() && accept(&path) => out.push(path),
            kind if kind.is_file() && relative.starts_with(SOURCES) => {
                // Source-only distribution deliberately ignores adjacent docs.
            }
            _ => {
                return Err(invalid(format!(
                    "unexpected exporter entry: {}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

fn source(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "java")
}

fn exporter(path: &Path) -> bool {
    path == Path::new("exporters/manifest.json")
        || path.extension().is_some_and(|ext| ext == "class")
            && [
                "exporters/client/dev/horizonlab/parity",
                "exporters/server/dev/horizonlab/parity",
            ]
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

fn stage(root: &Path, destination: &Path) -> io::Result<usize> {
    let root = root.canonicalize()?;
    let mut files = vec![LOCK.into(), SETTINGS.into()];
    collect(&root, Path::new(SOURCES), source, &mut files)?;
    collect(&root, Path::new("exporters"), exporter, &mut files)?;
    // Reject links in every component and do not touch the destination when
    // the packaged bundle doesn't match these original Horizon sources.
    for path in &files {
        let source = root.join(path);
        if !fs::symlink_metadata(&source)?.is_file() || source.canonicalize()? != source {
            return Err(invalid(format!(
                "linked exporter input: {}",
                path.display()
            )));
        }
    }
    if !horizon_prepare::exporters::available(&root) {
        return Err(invalid(
            "original exporter bundle does not match this Horizon release",
        ));
    }
    fs::create_dir(destination)?;
    let result = (|| {
        for path in &files {
            let target = destination.join(path);
            fs::create_dir_all(target.parent().unwrap())?;
            fs::copy(root.join(path), target)?;
        }
        if !horizon_prepare::exporters::available(destination) {
            return Err(invalid("staged exporter bundle failed verification"));
        }
        Ok(files.len())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [release, destination] = args.as_slice() else {
        return Err(invalid(
            "usage: stage_android_exporters VERIFIED_RELEASE NEW_DIRECTORY",
        ));
    };
    let count = stage(Path::new(release), Path::new(destination))?;
    println!("Staged {count} original Horizon exporter files; no Minecraft data packaged.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> Temp {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = env::temp_dir().join(format!(
            "horizon-stage-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join(SOURCES)).unwrap();
        fs::create_dir(root.join("exporters")).unwrap();
        Temp(root)
    }

    #[test]
    fn refuses_jar_without_creating_a_destination() {
        let temp = fixture();
        fs::write(temp.0.join("exporters/minecraft.jar"), b"foreign").unwrap();
        let out = temp.0.join("staged");
        assert!(
            stage(&temp.0, &out)
                .unwrap_err()
                .to_string()
                .contains("unexpected exporter entry")
        );
        assert!(!out.exists());
    }

    #[test]
    fn refuses_mismatched_classes_without_creating_a_destination() {
        let temp = fixture();
        fs::create_dir_all(temp.0.join("crates/horizon-prepare/src")).unwrap();
        fs::write(temp.0.join(LOCK), b"{}").unwrap();
        fs::write(temp.0.join(SETTINGS), b"test").unwrap();
        fs::write(temp.0.join("exporters/manifest.json"), b"{}").unwrap();
        let out = temp.0.join("staged");
        assert!(
            stage(&temp.0, &out)
                .unwrap_err()
                .to_string()
                .contains("does not match")
        );
        assert!(!out.exists());
    }
}
