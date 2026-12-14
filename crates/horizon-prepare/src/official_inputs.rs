//! Verified acquisition inputs for first setup. No network, entitlement checks,
//! executable loading or changes to a user's install take place in this module.
use crate::{
    artifacts::{safe_relative, Lock},
    pyjson::{loads, Value},
    sounds::asset_used_by_prepare,
};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_METADATA: usize = 16 * 1024 * 1024;
const MAX_INPUT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_INPUTS: usize = 32_768;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfficialInput {
    url: String,
    path: PathBuf,
    sha1: String,
    bytes: u64,
}

impl OfficialInput {
    /// The caller must enforce the same host policy on redirect responses.
    pub fn url(&self) -> &str {
        &self.url
    }
    /// Relative to a private, caller-owned acquisition staging directory.
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn sha1(&self) -> &str {
        &self.sha1
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Check a completed/staged stream. A transport should stage and publish
    /// atomically only after this check. Read at most one byte past the limit.
    pub fn matches(&self, stream: impl Read) -> io::Result<bool> {
        let mut hash = Sha1::new();
        let size = io::copy(&mut stream.take(self.bytes + 1), &mut hash)?;
        Ok(size == self.bytes && format!("{:x}", hash.finalize()) == self.sha1)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputProgress {
    pub verified_files: usize,
    pub total_files: usize,
    pub verified_bytes: u64,
    pub total_bytes: u64,
}

pub struct OfficialInputs {
    files: Vec<OfficialInput>,
    total_bytes: u64,
}

impl OfficialInputs {
    /// Build a plan from **trusted** Horizon release pins and the received
    /// Mojang metadata. Merely having a plan is not a right to use or
    /// distribute the game. A launcher owns sign-in, download and preparation.
    pub fn new(trusted_lock: &[u8], manifest: &[u8], index: &[u8]) -> Result<Self, String> {
        let lock = Lock::from_json(Path::new(""), parse(trusted_lock)?)?;
        let manifest_hash = sha1(manifest);
        let (doc, index_input) = checked_index_input(&lock, &manifest_hash, manifest)?;
        if index_input.bytes != index.len() as u64 || index_input.sha1 != sha1(index) {
            return Err("asset index does not match the pinned Mojang version".into());
        }
        let index = parse(index)?;
        let mut files = BTreeMap::new();
        add(&mut files, index_input)?;
        add(
            &mut files,
            OfficialInput {
                url: format!(
                    "https://piston-meta.mojang.com/v1/packages/{manifest_hash}/{}.json",
                    lock.version
                ),
                path: PathBuf::from(format!("minecraft/versions/{0}/{0}.json", lock.version)),
                sha1: manifest_hash,
                bytes: manifest.len() as u64,
            },
        )?;
        let downloads = member(&doc, "downloads")?;
        for (kind, path, pin) in [
            (
                "client",
                PathBuf::from(format!("minecraft/versions/{0}/{0}.jar", lock.version)),
                "client_sha1",
            ),
            ("server", PathBuf::from("server.jar"), "server_sha1"),
        ] {
            let input =
                from_manifest_file(member(downloads, kind)?, path, "piston-data.mojang.com")?;
            if input.sha1 != lock.pin(pin)? {
                return Err(format!("invalid pinned {kind} archive fingerprint"));
            }
            add(&mut files, input)?;
        }
        let libraries = member(&doc, "libraries")?
            .as_array()
            .ok_or("invalid official libraries list")?;
        // Portable superset: only the eventual exporter runtime decides which
        // Maven libraries it runs. The acquisition plan never loads natives.
        for library in libraries {
            let Some(artifact) = library.get("downloads").and_then(|d| d.get("artifact")) else {
                continue;
            };
            let relative = safe_relative(text(artifact, "path")?)
                .ok_or("invalid library destination in official metadata")?;
            add(
                &mut files,
                from_manifest_file(
                    artifact,
                    Path::new("minecraft/libraries").join(relative),
                    "libraries.minecraft.net",
                )?,
            )?;
        }

        let objects = member(&index, "objects")?
            .as_object()
            .ok_or("invalid Mojang asset index")?;
        for (name, value) in objects {
            if !asset_used_by_prepare(name) {
                continue;
            }
            let sha1 = fingerprint(value, "hash")?;
            let key = format!("{}/{}", &sha1[..2], sha1);
            add(
                &mut files,
                OfficialInput {
                    url: format!("https://resources.download.minecraft.net/{key}"),
                    path: Path::new("minecraft/assets/objects").join(key),
                    sha1,
                    bytes: size(value)?,
                },
            )?;
        }
        let files: Vec<_> = files.into_values().collect();
        let total_bytes = files
            .iter()
            .try_fold(0_u64, |sum, input| sum.checked_add(input.bytes))
            .filter(|&n| n <= MAX_INPUT_BYTES)
            .ok_or("official inputs exceed the staging budget")?;
        Ok(Self { files, total_bytes })
    }

    /// Discover and stage the release files, including the metadata bootstrap.
    ///
    /// The caller must pass a release-trusted lock, select one of its exact
    /// fingerprints, and authorize acquisition before invoking this worker.
    /// The transport must use verified TLS, must not follow redirects, and
    /// must return a body only for a complete HTTP 200 response. Call from a
    /// worker, not a render thread, and bound the transport's read time.
    /// Success means verified *inputs*, not yet playable resources.
    pub fn acquire(
        trusted_lock: &[u8],
        manifest_hash: &str,
        root: &Path,
        mut fetch: impl FnMut(&str) -> io::Result<Box<dyn Read>>,
        cancelled: impl Fn() -> bool,
        report: impl FnMut(InputProgress),
    ) -> io::Result<InputProgress> {
        let lock = Lock::from_json(Path::new(""), parse(trusted_lock).map_err(invalid_owned)?)
            .map_err(invalid_owned)?;
        if manifest_hash.len() != 40
            || !manifest_hash
                .bytes()
                .all(|c| b"0123456789abcdef".contains(&c))
            || !lock.manifest_accepted(manifest_hash)
        {
            return Err(invalid("unrecognized Mojang version metadata fingerprint"));
        }
        let root = root.canonicalize()?;
        let manifest_url = format!(
            "https://piston-meta.mojang.com/v1/packages/{manifest_hash}/{}.json",
            lock.version
        );
        let manifest_path = PathBuf::from(format!("minecraft/versions/{0}/{0}.json", lock.version));
        let manifest = read_metadata(
            &root,
            &manifest_path,
            &manifest_url,
            manifest_hash,
            None,
            &mut fetch,
            &cancelled,
        )?;
        let (_, index_input) =
            checked_index_input(&lock, manifest_hash, &manifest).map_err(invalid_owned)?;
        let index = read_metadata(
            &root,
            index_input.path(),
            index_input.url(),
            index_input.sha1(),
            Some(index_input.bytes()),
            &mut fetch,
            &cancelled,
        )?;
        let plan = Self::new(trusted_lock, &manifest, &index).map_err(invalid_owned)?;
        plan.stage(
            &root,
            |input| {
                let metadata = if input.path() == manifest_path {
                    Some(&manifest)
                } else if input.path() == index_input.path() {
                    Some(&index)
                } else {
                    None
                };
                match metadata {
                    Some(bytes) => Ok(Box::new(io::Cursor::new(bytes.clone()))),
                    None => fetch(input.url()),
                }
            },
            cancelled,
            report,
        )
    }

    pub fn files(&self) -> &[OfficialInput] {
        &self.files
    }
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Report only re-verified files, never a partial or corrupt cache entry.
    /// This reads only from the provided private staging directory.
    pub fn inspect(&self, root: &Path) -> io::Result<InputProgress> {
        let root = root.canonicalize()?;
        let mut progress = InputProgress {
            total_files: self.files.len(),
            total_bytes: self.total_bytes,
            ..InputProgress::default()
        };
        for input in &self.files {
            let path = root.join(input.path());
            let actual = match path.canonicalize() {
                Ok(actual) if actual == path => actual,
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let metadata = fs::symlink_metadata(&actual)?;
            if metadata.is_file()
                && metadata.len() == input.bytes
                && input.matches(File::open(actual)?)?
            {
                progress.verified_files += 1;
                progress.verified_bytes += input.bytes;
            }
        }
        Ok(progress)
    }

    /// Resume verified acquisition in a caller-owned, private directory. The
    /// launcher authenticates the owner and supplies its approved HTTPS
    /// transport; this method never selects a transport or sends credentials.
    /// No bytes are published until their expected size and hash both match.
    pub fn stage(
        &self,
        root: &Path,
        mut fetch: impl FnMut(&OfficialInput) -> io::Result<Box<dyn Read>>,
        cancelled: impl Fn() -> bool,
        mut report: impl FnMut(InputProgress),
    ) -> io::Result<InputProgress> {
        let root = root.canonicalize()?;
        let mut progress = InputProgress {
            total_files: self.files.len(),
            total_bytes: self.total_bytes,
            ..InputProgress::default()
        };
        report(progress);
        for input in &self.files {
            if cancelled() {
                return Err(cancelled_error());
            }
            let target = root.join(input.path());
            let parent = target
                .parent()
                .ok_or_else(|| invalid("missing staging parent"))?;
            create_contained_directories(&root, parent)?;
            let valid = match fs::symlink_metadata(&target) {
                Ok(metadata) if metadata.is_file() => {
                    metadata.len() == input.bytes && input.matches(File::open(&target)?)?
                }
                Ok(_) => return Err(invalid("staging input is not a plain file")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                Err(error) => return Err(error),
            };
            if !valid {
                let mut stream = fetch(input)?;
                let (temporary, mut file) = Temporary::create(parent)?;
                let mut digest = Sha1::new();
                let mut count = 0;
                let mut buffer = [0; 32 * 1024];
                loop {
                    if cancelled() {
                        return Err(cancelled_error());
                    }
                    let remaining = (input.bytes + 1 - count).min(buffer.len() as u64) as usize;
                    let length = match stream.read(&mut buffer[..remaining]) {
                        Ok(0) => break,
                        Ok(length) => length,
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(error) => return Err(error),
                    };
                    count += length as u64;
                    if count > input.bytes {
                        return Err(invalid("official input exceeds its expected size"));
                    }
                    digest.update(&buffer[..length]);
                    file.write_all(&buffer[..length])?;
                }
                if count != input.bytes || format!("{:x}", digest.finalize()) != input.sha1 {
                    return Err(invalid("official input failed verification"));
                }
                file.sync_all()?;
                drop(file);
                fs::rename(&temporary.0, target)?;
            }
            progress.verified_files += 1;
            progress.verified_bytes += input.bytes;
            report(progress);
        }
        Ok(progress)
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn cancelled_error() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "official acquisition cancelled")
}

fn create_contained_directories(root: &Path, target: &Path) -> io::Result<()> {
    let relative = target
        .strip_prefix(root)
        .map_err(|_| invalid("invalid staging path"))?;
    let mut path = root.to_path_buf();
    for piece in relative.components() {
        path.push(piece);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(invalid("staging directory is linked or is not a directory")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&path)?,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

struct Temporary(PathBuf);

impl Temporary {
    fn create(parent: &Path) -> io::Result<(Self, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..128 {
            let path = parent.join(format!(
                ".horizon-download-{}-{}.part",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
            {
                Ok(file) => return Ok((Self(path), file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free private staging file",
        ))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn add(files: &mut BTreeMap<PathBuf, OfficialInput>, input: OfficialInput) -> Result<(), String> {
    if let Some(first) = files.get(&input.path) {
        if first == &input {
            return Ok(());
        }
        return Err("conflicting official metadata for a staging path".into());
    }
    if files.len() == MAX_INPUTS {
        return Err("too many official inputs for staging".into());
    }
    files.insert(input.path.clone(), input);
    Ok(())
}

fn checked_index_input(
    lock: &Lock,
    manifest_hash: &str,
    manifest: &[u8],
) -> Result<(Value, OfficialInput), String> {
    if !lock.manifest_accepted(manifest_hash) {
        return Err("unrecognized Mojang version metadata".into());
    }
    let doc = parse(manifest)?;
    if text(&doc, "id")? != lock.version {
        return Err("Mojang version metadata differs from the Horizon version".into());
    }
    let assets = member(&doc, "assetIndex")?;
    let index_id = text(assets, "id")?;
    if index_id.is_empty() || !index_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid official asset index identity".into());
    }
    let index = from_manifest_file(
        assets,
        PathBuf::from(format!("minecraft/assets/indexes/{index_id}.json")),
        "piston-meta.mojang.com",
    )?;
    if !lock.asset_index_accepted(&index.sha1) || index.bytes > MAX_METADATA as u64 {
        return Err("unrecognized Mojang asset index".into());
    }
    Ok((doc, index))
}

fn invalid_owned(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_metadata(
    root: &Path,
    relative: &Path,
    url: &str,
    hash: &str,
    size: Option<u64>,
    fetch: &mut impl FnMut(&str) -> io::Result<Box<dyn Read>>,
    cancelled: &impl Fn() -> bool,
) -> io::Result<Vec<u8>> {
    let limit = size.unwrap_or(MAX_METADATA as u64);
    let read = |mut body: Box<dyn Read>| -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut buffer = [0; 32 * 1024];
        while bytes.len() as u64 <= limit {
            if cancelled() {
                return Err(cancelled_error());
            }
            let take = (limit + 1 - bytes.len() as u64).min(buffer.len() as u64) as usize;
            let count = body.read(&mut buffer[..take])?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
        if bytes.len() as u64 > limit
            || size.is_some_and(|n| n != bytes.len() as u64)
            || sha1(&bytes) != hash
        {
            return Err(invalid(
                "official metadata failed length or fingerprint verification",
            ));
        }
        Ok(bytes)
    };
    if cancelled() {
        return Err(cancelled_error());
    }
    // Read a cached document only if every path segment resolves inside this
    // private directory without aliases. stage() still verifies it on reuse.
    let cached = root.join(relative);
    match cached.canonicalize() {
        Ok(actual) if actual == cached && fs::symlink_metadata(&actual)?.is_file() => {
            match read(Box::new(File::open(&actual)?)) {
                Err(err) if err.kind() == io::ErrorKind::InvalidData => (),
                result => return result,
            }
        }
        Ok(_) => return Err(invalid("official metadata cache is not a plain file")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err),
    }
    read(fetch(url)?)
}

fn from_manifest_file(doc: &Value, path: PathBuf, host: &str) -> Result<OfficialInput, String> {
    let url = text(doc, "url")?;
    let scheme = format!("https://{host}/");
    if !url.strip_prefix(&scheme).is_some_and(|tail| {
        !tail.is_empty()
            && tail
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/._-+~".contains(&c))
    }) {
        return Err("unsupported URL in official manifest".into());
    }
    Ok(OfficialInput {
        url: url.into(),
        path,
        sha1: fingerprint(doc, "sha1")?,
        bytes: size(doc)?,
    })
}

fn sha1(bytes: &[u8]) -> String {
    format!("{:x}", Sha1::digest(bytes))
}

fn parse(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > MAX_METADATA {
        return Err("official metadata exceeds its size limit".into());
    }
    loads(std::str::from_utf8(bytes).map_err(|error| error.to_string())?)
}

fn member<'a>(doc: &'a Value, k: &str) -> Result<&'a Value, String> {
    doc.get(k)
        .ok_or_else(|| format!("missing {k} in official metadata"))
}

fn text<'a>(doc: &'a Value, k: &str) -> Result<&'a str, String> {
    member(doc, k)?
        .as_str()
        .ok_or_else(|| format!("invalid {k} in official metadata"))
}

fn fingerprint(doc: &Value, k: &str) -> Result<String, String> {
    let h = text(doc, k)?;
    if h.len() != 40 || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid official file fingerprint".into());
    }
    Ok(h.to_ascii_lowercase())
}

fn size(doc: &Value) -> Result<u64, String> {
    member(doc, "size")?
        .as_i64()
        .and_then(|size| u64::try_from(size).ok())
        .filter(|&size| size <= MAX_INPUT_BYTES)
        .ok_or_else(|| "invalid official file size".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(host: &str, library: &str) -> (String, String, String) {
        let jar = sha1(b"jar");
        let ogg = sha1(b"ogg");
        let index = format!(
            r#"{{"objects":{{
            "minecraft/sounds/one.ogg":{{"hash":"{ogg}","size":3}},
            "minecraft/sounds/two.ogg":{{"hash":"{ogg}","size":3}},
            "unrelated/not_played":{{"hash":"{jar}","size":3}}
        }}}}"#
        );
        let index_hash = sha1(index.as_bytes());
        let manifest = format!(
            r#"{{
            "id":"26.3",
            "assetIndex":{{"id":"34","url":"https://piston-meta.mojang.com/index.json","sha1":"{index_hash}","size":{}}},
            "downloads":{{
                "client":{{"url":"https://{host}/client.jar","sha1":"{jar}","size":3}},
                "server":{{"url":"https://piston-data.mojang.com/server.jar","sha1":"{jar}","size":3}}
            }},
            "libraries":[{{"downloads":{{"artifact":{{"url":"https://libraries.minecraft.net/lib.jar","path":"{library}","sha1":"{jar}","size":3}}}}}}]
        }}"#,
            index.len()
        );
        let manifest_hash = sha1(manifest.as_bytes());
        let pins = format!(
            r#"{{"minecraft":{{
            "version":"26.3","java_major":25,
            "manifest_sha1":"{manifest_hash}","accepted_asset_index_sha1":["{index_hash}"],
            "client_sha1":"{jar}","server_sha1":"{jar}"
        }}}}"#
        );
        (pins, manifest, index)
    }

    fn plan(parts: &(String, String, String)) -> Result<OfficialInputs, String> {
        OfficialInputs::new(parts.0.as_bytes(), parts.1.as_bytes(), parts.2.as_bytes())
    }

    struct Staging(PathBuf);
    impl Staging {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "horizon-official-plan-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Staging {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bootstrap_verifies_inputs_and_resumes_offline() {
        let (pins, manifest, index) = fixture("piston-data.mojang.com", "lib.jar");
        let hash = sha1(manifest.as_bytes());
        let home = Staging::new();
        let mut urls = Vec::new();
        let result = OfficialInputs::acquire(
            pins.as_bytes(),
            &hash,
            &home.0,
            |url| {
                urls.push(url.to_owned());
                let bytes = if url.ends_with("/26.3.json") {
                    manifest.as_bytes()
                } else if url.ends_with("/index.json") {
                    index.as_bytes()
                } else if url.starts_with("https://resources.download.minecraft.net/") {
                    b"ogg"
                } else {
                    b"jar"
                };
                Ok(Box::new(io::Cursor::new(bytes.to_vec())))
            },
            || false,
            |_| {},
        )
        .unwrap();
        assert_eq!(urls.len(), 6);
        assert!(urls[0].ends_with(&format!("/{hash}/26.3.json")));
        assert_eq!(urls[1], "https://piston-meta.mojang.com/index.json");
        assert_eq!(result.verified_files, 6);
        let resumed = OfficialInputs::acquire(
            pins.as_bytes(),
            &hash,
            &home.0,
            |_| panic!("fully verified cache must not redownload any file"),
            || false,
            |_| {},
        )
        .unwrap();
        assert_eq!(resumed, result);
    }

    #[test]
    fn corrupted_bootstrap_metadata_never_contacts_another_origin_or_stages() {
        let (pins, manifest, _) = fixture("piston-data.mojang.com", "lib.jar");
        let home = Staging::new();
        let mut calls = 0;
        let error = OfficialInputs::acquire(
            pins.as_bytes(),
            &sha1(manifest.as_bytes()),
            &home.0,
            |url| {
                calls += 1;
                assert!(url.ends_with("/26.3.json"));
                Ok(Box::new(io::Cursor::new(b"bad")))
            },
            || false,
            |_| {},
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(calls, 1);
        assert_eq!(fs::read_dir(&home.0).unwrap().count(), 0);
    }

    #[test]
    fn only_verified_complete_cached_inputs_count() {
        let parts = fixture("piston-data.mojang.com", "tools/example/lib.jar");
        let inputs = plan(&parts).unwrap();
        assert_eq!(inputs.files().len(), 6); // manifest, index, 2 jars, library, 1 shared sound
        assert_eq!(
            inputs.total_bytes(),
            (parts.1.len() + parts.2.len() + 12) as u64
        );
        let home = Staging::new();
        let server = inputs
            .files()
            .iter()
            .find(|f| f.path() == Path::new("server.jar"))
            .unwrap();
        assert!(!server.matches(&b"jarjunk"[..]).unwrap());
        assert_eq!(inputs.inspect(&home.0).unwrap().verified_files, 0);
        fs::write(home.0.join(server.path()), b"bad").unwrap();
        assert_eq!(inputs.inspect(&home.0).unwrap().verified_files, 0);
        fs::write(home.0.join(server.path()), b"jar").unwrap();
        let progress = inputs.inspect(&home.0).unwrap();
        assert_eq!(progress.verified_files, 1);
        assert_eq!(progress.verified_bytes, 3);
    }

    #[test]
    fn acquisition_resumes_without_publishing_a_corrupt_response() {
        let parts = fixture("piston-data.mojang.com", "tools/example/lib.jar");
        let inputs = plan(&parts).unwrap();
        let home = Staging::new();
        let fetch = |file: &OfficialInput| -> io::Result<Box<dyn Read>> {
            let path = file.path().to_str().unwrap();
            let bytes = if path.ends_with("26.3.json") {
                parts.1.as_bytes().to_vec()
            } else if path.ends_with("34.json") {
                parts.2.as_bytes().to_vec()
            } else if path.contains("objects") {
                b"ogg".to_vec()
            } else {
                b"jar".to_vec()
            };
            Ok(Box::new(io::Cursor::new(bytes)))
        };
        let interrupted = inputs.stage(
            &home.0,
            |file| {
                if file.path() == Path::new("server.jar") {
                    return Ok(Box::new(io::Cursor::new(b"corrupt".to_vec())));
                }
                fetch(file)
            },
            || false,
            |_| {},
        );
        assert_eq!(interrupted.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(!home.0.join("server.jar").exists());
        assert_eq!(inputs.inspect(&home.0).unwrap().verified_files, 5);
        assert_eq!(fs::read_dir(&home.0).unwrap().count(), 1);
        let mut fetched = Vec::new();
        let mut reports = Vec::new();
        let final_progress = inputs
            .stage(
                &home.0,
                |file| {
                    fetched.push(file.path().to_owned());
                    fetch(file)
                },
                || false,
                |p| reports.push(p),
            )
            .unwrap();
        assert_eq!(fetched, [PathBuf::from("server.jar")]);
        assert_eq!(final_progress.verified_files, 6);
        assert_eq!(final_progress.verified_bytes, inputs.total_bytes());
        assert_eq!(reports.first().unwrap().verified_files, 0);
        assert_eq!(reports.last(), Some(&final_progress));
    }

    #[test]
    fn cancellation_does_not_count_or_publish_the_file_in_flight() {
        use std::cell::Cell;

        let inputs = plan(&fixture("piston-data.mojang.com", "lib.jar")).unwrap();
        let home = Staging::new();
        let cancelled = Cell::new(false);
        let result = inputs.stage(
            &home.0,
            |_| {
                cancelled.set(true);
                Ok(Box::new(io::Cursor::new(b"not to be read".to_vec())))
            },
            || cancelled.get(),
            |_| {},
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(inputs.inspect(&home.0).unwrap().verified_files, 0);
    }

    #[test]
    fn rejects_changed_metadata_with_unchanged_pins() {
        let (pins, manifest, index) = fixture("piston-data.mojang.com", "lib.jar");
        assert!(OfficialInputs::new(
            pins.as_bytes(),
            (manifest.clone() + " ").as_bytes(),
            index.as_bytes()
        )
        .is_err());
        assert!(OfficialInputs::new(
            pins.as_bytes(),
            manifest.as_bytes(),
            (index + " ").as_bytes()
        )
        .is_err());
    }

    #[test]
    fn official_host_and_contained_destination_are_required_even_with_matching_hashes() {
        assert!(plan(&fixture("piston-data.mojang.com.evil.example", "lib.jar")).is_err());
        assert!(plan(&fixture("piston-data.mojang.com", "../lib.jar")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_matching_file_through_a_link_is_not_staged() {
        let inputs = plan(&fixture("piston-data.mojang.com", "lib.jar")).unwrap();
        let home = Staging::new();
        let other = Staging::new();
        fs::write(other.0.join("server.jar"), b"jar").unwrap();
        std::os::unix::fs::symlink(other.0.join("server.jar"), home.0.join("server.jar")).unwrap();
        assert_eq!(inputs.inspect(&home.0).unwrap().verified_files, 0);
    }
}
