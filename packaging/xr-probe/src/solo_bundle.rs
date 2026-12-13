//! One-time installation of user-supplied prepared resources and a private
//! copy of a world from an OS-granted stream. Never replace a live slot.
use anyhow::{Context, Result, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

const MARKER: &str = "horizon-solo.txt";
const FORMAT: &[u8] = b"horizon-solo-bundle-v1\n";
const ZIP_BYTES: u64 = 512 << 20;
const UNPACKED_BYTES: u64 = 1536 << 20;
const FILE_BYTES: u64 = 512 << 20;
const MAX_ENTRIES: usize = 96_000;

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn install(
    source: impl Read,
    app_private: &Path,
    validate: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let dest = app_private.join("horizon-solo");
    ensure!(
        matches!(fs::symlink_metadata(&dest), Err(e) if e.kind() == io::ErrorKind::NotFound),
        "a private solo slot already exists; it was not replaced"
    );
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| anyhow::anyhow!("{e}"))?;
    let path = app_private.join(format!(
        ".horizon-solo-import-{:032x}",
        u128::from_le_bytes(random)
    ));
    fs::create_dir(&path)?;
    let stage = Stage(path);
    let work = stage.0.join("world");
    fs::create_dir(&work)?;

    // Android ContentProviders may supply a stream without seeking. Keep the
    // input on disk; never allocate a buffer the size of the ZIP.
    let mut archive = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(stage.0.join("incoming.zip"))?;
    let n = io::copy(&mut source.take(ZIP_BYTES + 1), &mut archive)?;
    ensure!(
        n <= ZIP_BYTES,
        "solo archive exceeds the compressed size limit"
    );
    archive.seek(SeekFrom::Start(0))?;
    extract(archive, &work)?;
    validate(&work)?;
    renameat_with(CWD, &work, CWD, dest, RenameFlags::NOREPLACE)
        .context("publish private solo slot without replacing an existing save")?;
    Ok(())
}

fn accepted(name: &str, dir: bool) -> bool {
    if name.contains('\\') || name.starts_with('/') || name.contains('\0') {
        return false;
    }
    let name = if dir {
        name.trim_end_matches('/')
    } else {
        name
    };
    if name
        .split('/')
        .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return false;
    }
    let p = Path::new(name);
    if p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return false;
    }
    if dir && matches!(name, "resources" | "saves" | "saves/fixture") {
        return true;
    }
    if name.starts_with("resources/") {
        return true;
    }
    if let Some(world) = name.strip_prefix("saves/fixture/") {
        // Do not import a stale lock, or execute a world-added data pack.
        return !matches!(world.split('/').next(), Some("session.lock" | "datapacks"));
    }
    false
}

fn extract(file: File, output: &Path) -> Result<()> {
    let mut zip = ZipArchive::new(file).context("open solo ZIP")?;
    ensure!(zip.len() <= MAX_ENTRIES, "too many solo ZIP entries");
    let mut total: u64 = 0;
    let mut marker = false;
    for i in 0..zip.len() {
        let item = zip.by_index(i)?;
        let name = item.name()?.into_owned();
        ensure!(
            !item.encrypted() && !item.is_symlink(),
            "encrypted or linked solo ZIP entry"
        );
        if name == MARKER {
            ensure!(
                !marker && item.is_file() && item.size() == FORMAT.len() as u64,
                "invalid solo bundle marker"
            );
            let mut value = Vec::new();
            item.take(FORMAT.len() as u64 + 1).read_to_end(&mut value)?;
            ensure!(value == FORMAT, "unrecognized solo bundle format");
            marker = true;
            continue;
        }
        let dir = item.is_dir();
        ensure!(accepted(&name, dir), "unexpected solo ZIP entry: {name}");
        let target = output.join(name);
        if dir {
            fs::create_dir_all(target)?;
        } else {
            let bytes = item.size();
            total = total
                .checked_add(bytes)
                .context("solo archive size overflow")?;
            ensure!(
                item.is_file() && bytes <= FILE_BYTES && total <= UNPACKED_BYTES,
                "invalid solo data size"
            );
            fs::create_dir_all(target.parent().context("missing solo data directory")?)?;
            let mut dst = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(target)?;
            ensure!(
                io::copy(&mut item.take(bytes + 1), &mut dst)? == bytes,
                "invalid solo ZIP entry size"
            );
        }
    }
    ensure!(marker, "missing solo bundle marker");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, data) in entries {
            archive
                .start_file(*path, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(data).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    #[test]
    fn resources_only_bundle_leaves_world_creation_to_the_server() {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!(
            "solo-zip-first-world-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&root).unwrap();
        let work = Stage(root);
        let manifest = format!(
            r#"{{"minecraft":"{}","data_version":{}}}"#,
            horizon_core::VANILLA_VERSION,
            horizon_core::version::DATA_VERSION,
        );
        let resources_only = zip(&[
            (MARKER, FORMAT),
            ("resources/horizon-resources.json", manifest.as_bytes()),
        ]);
        install(resources_only.as_slice(), &work.0, |path| {
            let paths =
                horizon_game::SoloPaths::first_world(&path.join("resources"), path, "fixture")?;
            assert!(!paths.world().exists());
            Ok(())
        })
        .unwrap();
        let installed = work.0.join("horizon-solo");
        assert!(!installed.join("saves").exists());
        assert_eq!(
            fs::read_to_string(installed.join("resources/horizon-resources.json")).unwrap(),
            manifest
        );
    }

    #[test]
    fn only_a_validated_new_bundle_is_published() {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!(
            "solo-zip-test-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&root).unwrap();
        let work = Stage(root);
        let invalid = zip(&[(MARKER, FORMAT), ("saves/fixture/../outside", b"bad")]);
        assert!(install(invalid.as_slice(), &work.0, |_| Ok(())).is_err());
        assert_eq!(fs::read_dir(&work.0).unwrap().count(), 0);

        let valid = zip(&[
            (MARKER, FORMAT),
            ("resources/data.txt", b"resource"),
            ("saves/fixture/level.dat", b"original"),
        ]);
        assert!(
            install(valid.as_slice(), &work.0, |_| anyhow::bail!(
                "preflight failed"
            ))
            .is_err()
        );
        assert_eq!(fs::read_dir(&work.0).unwrap().count(), 0);
        install(valid.as_slice(), &work.0, |p| {
            assert_eq!(fs::read(p.join("saves/fixture/level.dat"))?, b"original");
            Ok(())
        })
        .unwrap();
        let replace = zip(&[
            (MARKER, FORMAT),
            ("saves/fixture/level.dat", b"replacement"),
        ]);
        assert!(install(replace.as_slice(), &work.0, |_| Ok(())).is_err());
        assert_eq!(
            fs::read(work.0.join("horizon-solo/saves/fixture/level.dat")).unwrap(),
            b"original"
        );
        assert_eq!(fs::read_dir(&work.0).unwrap().count(), 1);
    }
}
