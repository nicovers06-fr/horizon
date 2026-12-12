//! Import one bounded preview into a fresh private cache directory.
use std::{
    fs::{self, OpenOptions},
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use zip::ZipArchive;

const ARCHIVE_MAX: u64 = 16 * 1024 * 1024;
const REGION_MAX: u64 = 8 * 1024 * 1024;
const TOTAL_MAX: u64 = 32 * 1024 * 1024;
const FORMAT: &[u8] = b"horizon-anvil-preview-v1\n";

const EDITABLE_FORMAT: &[u8] = b"horizon-anvil-editable-v1\n";

pub(crate) struct TempPreview(PathBuf, bool);

impl TempPreview {
    pub(crate) fn load(src: impl Read, cache: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        src.take(ARCHIVE_MAX + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= ARCHIVE_MAX, "preview ZIP too large");
        let archive = ZipArchive::new(Cursor::new(bytes)).context("open preview ZIP")?;
        ensure!(archive.len() <= 34, "too many preview entries");
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
        let root = cache.join(format!(
            "horizon-import-{:032x}",
            u128::from_le_bytes(random)
        ));
        fs::create_dir(&root)?;
        let mut staged = Self(root, false);
        staged.extract(archive)?;
        crate::check_preview(staged.path())?;
        Ok(staged)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    #[cfg(any(test, target_os = "android"))]
    pub(crate) fn editable(&self) -> bool {
        self.1
    }

    fn extract(&mut self, mut archive: ZipArchive<Cursor<Vec<u8>>>) -> Result<()> {
        fs::create_dir(self.0.join("region"))?;
        let mut marker = false;
        let mut total = 0;
        for i in 0..archive.len() {
            let item = archive.by_index(i)?;
            let name = item.name()?;
            if name == "region/" && item.is_dir() {
                continue;
            }
            ensure!(
                item.is_file() && !item.is_symlink() && !item.encrypted(),
                "preview ZIP must contain plain files"
            );
            if name == "horizon-preview.txt" {
                ensure!(
                    !marker
                        && [FORMAT.len(), EDITABLE_FORMAT.len()].contains(&(item.size() as usize)),
                    "invalid preview format marker"
                );
                let mut format = Vec::new();
                item.take(EDITABLE_FORMAT.len() as u64 + 1)
                    .read_to_end(&mut format)?;
                ensure!(
                    format == FORMAT || format == EDITABLE_FORMAT,
                    "unrecognized preview format"
                );
                self.1 = format == EDITABLE_FORMAT;
                marker = true;
                continue;
            }
            let limit = entry_limit(&name)?;
            let path = self.0.join(name.as_ref());
            let declared = item.size();
            ensure!(
                declared <= limit && total + declared <= TOTAL_MAX,
                "preview data too large"
            );
            let mut output = OpenOptions::new().write(true).create_new(true).open(path)?;
            let copied = io::copy(&mut item.take(declared + 1), &mut output)?;
            ensure!(copied == declared, "invalid preview entry size");
            total += copied;
        }
        ensure!(marker, "missing Horizon preview format marker");
        Ok(())
    }
}

fn entry_limit(name: &str) -> Result<u64> {
    if name == "origin.txt" {
        return Ok(128);
    }
    let rest = name
        .strip_prefix("region/r.")
        .and_then(|s| s.strip_suffix(".mca"));
    let (x, z) = rest
        .and_then(|s| s.split_once('.'))
        .context("unexpected preview ZIP entry")?;
    for coordinate in [x, z] {
        let value: i32 = coordinate.parse().context("invalid region coordinate")?;
        ensure!(
            coordinate == value.to_string() && (-58594..=58593).contains(&value),
            "invalid region coordinate"
        );
    }
    Ok(REGION_MAX)
}

impl Drop for TempPreview {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    pub(crate) fn pack(entries: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn imports_regions_into_private_cache_preserving_source_and_removing_temp_copy() {
        use crate::region_preview::tests::Fixture;
        use std::collections::BTreeMap;
        let source = Fixture::new();
        let cache = Fixture::new();
        let mut files = BTreeMap::new();
        for x in [-1, 0] {
            for z in -2..=0 {
                let p = source.write(x, z, "minecraft:cobblestone");
                files.insert(p.clone(), fs::read(p).unwrap());
            }
        }
        let mut entries = vec![
            ("horizon-preview.txt", FORMAT.to_vec()),
            ("origin.txt", b"0 64 0 3\n".to_vec()),
        ];
        for (path, data) in &files {
            entries.push((
                path.strip_prefix(&source.0).unwrap().to_str().unwrap(),
                data.clone(),
            ));
        }
        for (marker, editable) in [(FORMAT, false), (EDITABLE_FORMAT, true)] {
            entries[0].1 = marker.to_vec();
            let bytes = pack(entries.clone());
            let temp = TempPreview::load(&bytes[..], &cache.0).unwrap();
            let path = temp.path().to_owned();
            assert_eq!(temp.editable(), editable);
            assert_eq!(fs::read(path.join("origin.txt")).unwrap(), b"0 64 0 3\n");
            assert!(path.join("region/r.-1.-1.mca").exists());
            drop(temp);
            assert!(!path.exists());
        }
        for (path, data) in files {
            assert_eq!(fs::read(path).unwrap(), data);
        }
    }

    #[test]
    fn rejects_invalid_archive_without_publishing_any_import() {
        let cache = crate::region_preview::tests::Fixture::new();
        for entries in [
            vec![("region/../../escape", vec![1])],
            vec![("origin.txt", vec![0; 129])],
            vec![
                ("horizon-preview.txt", FORMAT.to_vec()),
                ("origin.txt", b"0 64 0 7\n".to_vec()),
            ],
        ] {
            let bytes = pack(entries);
            assert!(TempPreview::load(&bytes[..], &cache.0).is_err());
            assert_eq!(fs::read_dir(&cache.0).unwrap().count(), 0);
        }
    }
}
