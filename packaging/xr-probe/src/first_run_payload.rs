//! Open the APK's signed, data-only runtime in a private staging directory.
//! The JVM executable and its native code always come from Android's installer.
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const INDEX: &str = "payload-v1.tsv";
const MAX_INDEX: u64 = 256 << 10;
const MAX_PAYLOAD: u64 = 256 << 20;
const MAX_FILE: u64 = 128 << 20;
// The pinned Bionic Java 25 image's modules member is 150,232,464 bytes.
// Keep every other file's bound unchanged and preserve the aggregate limit.
const MAX_JAVA_MODULES: u64 = 160 << 20;
const MAX_ENTRIES: usize = 4096;

#[derive(Debug)]
pub(crate) struct Payload {
    pub java: PathBuf,
    pub native_dir: PathBuf,
    pub java_home: PathBuf,
    pub exporters: PathBuf,
}

fn library(name: &str) -> bool {
    name.strip_prefix("lib")
        .and_then(|n| n.strip_suffix(".so"))
        .is_some_and(|n| {
            !n.is_empty()
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

fn safe(name: &str) -> bool {
    name.len() <= 512
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./$-".contains(&b))
        && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn inspect(name: &str) -> Result<(PathBuf, Option<&str>)> {
    ensure!(safe(name), "invalid bundled payload path");
    if let Some(name) = name.strip_prefix("jvm/links/") {
        ensure!(library(name), "invalid installed Java library");
        let target = if name == "libjvm.so" {
            "jdk/lib/server"
        } else {
            "jdk/lib"
        };
        return Ok((Path::new(target).join(name), Some(name)));
    }
    if let Some(name) = name.strip_prefix("jvm/runtime/") {
        ensure!(
            matches!(name, "modules" | "jvm.cfg" | "tzdb.dat"),
            "unexpected Java runtime file"
        );
        return Ok((Path::new("jdk/lib").join(name), None));
    }
    if let Some(name) = name.strip_prefix("jvm/security/") {
        ensure!(
            matches!(name, "cacerts" | "blocked.certs" | "public_suffix_list.dat"),
            "unexpected Java security file"
        );
        return Ok((Path::new("jdk/lib/security").join(name), None));
    }
    if let Some(name) = name.strip_prefix("jvm/conf/") {
        ensure!(
            !name.ends_with(".so") && !name.ends_with(".jar"),
            "unexpected Java configuration file"
        );
        return Ok((Path::new("jdk/conf").join(name), None));
    }
    if let Some(name) = name.strip_prefix("jvm/openjdk-legal/") {
        return Ok((Path::new("jdk/legal").join(name), None));
    }
    if let Some(name) = name.strip_prefix("horizon/") {
        let class = name.ends_with(".class")
            && [
                "exporters/client/dev/horizonlab/parity/",
                "exporters/server/dev/horizonlab/parity/",
            ]
            .iter()
            .any(|prefix| name.starts_with(prefix));
        let source = name.ends_with(".java")
            && name.starts_with("mods/horizon/src/test/java/dev/horizonlab/parity/");
        ensure!(
            class
                || source
                || matches!(
                    name,
                    "research-lock.json"
                        | "crates/horizon-prepare/src/exporters.rs"
                        | "exporters/manifest.json"
                ),
            "unexpected Horizon exporter file"
        );
        return Ok((Path::new("horizon").join(name), None));
    }
    anyhow::bail!("unexpected first-run payload file");
}

fn file_limit(name: &str) -> u64 {
    if name == "jvm/runtime/modules" {
        MAX_JAVA_MODULES
    } else {
        MAX_FILE
    }
}

fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| info.is_file())
}

pub(crate) fn stage<R: Read>(
    scratch: &Path,
    native_dir: &Path,
    open: impl Fn(&str) -> Result<R>,
    cancelled: impl Fn() -> bool,
) -> Result<Payload> {
    let native_dir = native_dir.canonicalize()?;
    let java = native_dir.join("libhorizon_java.so");
    ensure!(
        regular(&java),
        "signed Android Java launcher is not installed"
    );
    ensure!(!cancelled(), "cancelled");
    let mut index = String::new();
    open(INDEX)?
        .take(MAX_INDEX + 1)
        .read_to_string(&mut index)?;
    ensure!(
        index.len() as u64 <= MAX_INDEX,
        "first-run payload index too large"
    );
    let mut lines = index.lines();
    ensure!(
        lines.next() == Some("horizon-first-run-v1"),
        "unrecognized first-run payload"
    );
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    for line in lines {
        let (size, name) = line
            .split_once('\t')
            .context("invalid first-run payload record")?;
        let size: u64 = size.parse()?;
        let (target, link) = inspect(name)?;
        ensure!(seen.insert(name), "duplicate first-run resource");
        if let Some(library) = link {
            ensure!(
                size == 0 && regular(&native_dir.join(library)),
                "invalid link to an installed Java library"
            );
        }
        total = total
            .checked_add(size)
            .context("oversized first-run payload")?;
        ensure!(
            size <= file_limit(name) && total <= MAX_PAYLOAD && files.len() < MAX_ENTRIES,
            "oversized first-run payload"
        );
        files.push((name, size, target, link));
    }
    for required in [
        "jvm/runtime/modules",
        "jvm/runtime/jvm.cfg",
        "jvm/conf/security/java.security",
        "jvm/links/libjava.so",
        "jvm/links/libjvm.so",
        "horizon/research-lock.json",
        "horizon/exporters/manifest.json",
    ] {
        ensure!(
            seen.contains(required),
            "incomplete signed first-run payload"
        );
    }
    let stage = scratch.join("first-run-payload");
    fs::create_dir(&stage)?;
    let result = (|| {
        for (name, size, relative, link) in files {
            ensure!(!cancelled(), "cancelled");
            let path = stage.join(relative);
            fs::create_dir_all(path.parent().expect("contained payload"))?;
            if let Some(library) = link {
                std::os::unix::fs::symlink(native_dir.join(library), path)?;
            } else {
                let mut file = File::create_new(&path)?;
                let mut asset = open(name)?.take(size + 1);
                // Keep cancellation responsive during the large modules file.
                let mut remaining = size + 1;
                let mut count = 0;
                while remaining > 0 {
                    ensure!(!cancelled(), "cancelled");
                    let n = io::copy(&mut (&mut asset).take(remaining.min(512 << 10)), &mut file)?;
                    if n == 0 {
                        break;
                    }
                    count += n;
                    remaining -= n;
                }
                ensure!(
                    count == size,
                    "signed first-run asset size differs from its index"
                );
            }
        }
        Ok(Payload {
            java,
            native_dir,
            java_home: stage.join("jdk"),
            exporters: stage.join("horizon"),
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, io::Cursor, time::SystemTime};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> (Fixture, BTreeMap<String, Vec<u8>>) {
        let paths = Fixture(std::env::temp_dir().join(format!(
                "horizon-payload-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            )));
        fs::create_dir_all(paths.0.join("lib")).unwrap();
        for name in ["libhorizon_java.so", "libjava.so", "libjvm.so"] {
            fs::write(paths.0.join("lib").join(name), "native").unwrap();
        }
        let mut files: BTreeMap<_, _> = [
            ("jvm/runtime/modules", b"modules".as_slice()),
            ("jvm/runtime/jvm.cfg", b"cfg"),
            ("jvm/conf/security/java.security", b"security"),
            ("jvm/links/libjava.so", b""),
            ("jvm/links/libjvm.so", b""),
            ("horizon/research-lock.json", b"lock"),
            ("horizon/exporters/manifest.json", b"manifest"),
        ]
        .into_iter()
        .map(|(n, b)| (n.to_owned(), b.to_vec()))
        .collect();
        let index = files
            .iter()
            .fold(String::from("horizon-first-run-v1\n"), |mut s, (n, b)| {
                use std::fmt::Write as _;
                writeln!(s, "{}\t{}", b.len(), n).unwrap();
                s
            });
        files.insert(INDEX.to_owned(), index.into_bytes());
        (paths, files)
    }

    #[test]
    fn only_the_pinned_runtime_module_path_gets_the_larger_limit() {
        let modules = "jvm/runtime/modules";
        assert!(150_232_464 <= file_limit(modules));
        assert!(file_limit(modules) < MAX_PAYLOAD);
        assert!(150_232_464 > file_limit("jvm/runtime/jvm.cfg"));
        assert!(150_232_464 > file_limit("horizon/exporters/manifest.json"));
        assert_eq!(file_limit("jvm/openjdk-legal/modules"), MAX_FILE);
    }

    #[test]
    fn signed_stage_keeps_native_libraries_in_installed_location() {
        let (f, files) = fixture();
        let lib = f.0.join("lib");
        let artefact = stage(&f.0, &lib, |name| Ok(Cursor::new(&files[name])), || false).unwrap();
        assert_eq!(artefact.java, lib.join("libhorizon_java.so"));
        assert_eq!(artefact.native_dir, lib);
        assert_eq!(
            fs::read_link(artefact.java_home.join("lib/server/libjvm.so")).unwrap(),
            lib.join("libjvm.so")
        );
        assert_eq!(
            fs::read(artefact.exporters.join("research-lock.json")).unwrap(),
            b"lock"
        );
        assert!(stage(&f.0, &lib, |name| Ok(Cursor::new(&files[name])), || false).is_err());
    }

    #[test]
    fn rejects_foreign_or_truncated_payload_and_cleans_scratch() {
        let (f, mut files) = fixture();
        let lib = f.0.join("lib");
        files.remove("jvm/runtime/modules");
        assert!(
            stage(
                &f.0,
                &lib,
                |name| Ok(Cursor::new(
                    files.get(name).map(Vec::as_slice).unwrap_or_default()
                )),
                || false
            )
            .is_err()
        );
        assert!(!f.0.join("first-run-payload").exists());
        files
            .get_mut(INDEX)
            .unwrap()
            .extend_from_slice(b"7\thorizon/../client.jar\n");
        assert!(stage(&f.0, &lib, |name| Ok(Cursor::new(&files[name])), || false).is_err());
        assert!(!f.0.join("first-run-payload").exists());
    }
}

/// Android is the trust boundary for locating the signed APK and native libraries.
/// No content-URI, external folder, caller-provided archive or environment input.
#[cfg(all(target_os = "android", horizon_first_run_payload))]
pub(crate) fn stage_android(
    app: &android_activity::AndroidApp,
    slot: &super::solo_slot::SoloSlot,
    cancelled: impl Fn() -> bool,
) -> Result<Option<Payload>> {
    use jni::{
        JavaVM, jni_sig, jni_str,
        objects::{JObject, JString},
        refs::Global,
    };
    use std::ffi::CString;

    let assets = app.asset_manager();
    let open = |name: &str| {
        let path = CString::new(format!("first-run/{name}"))?;
        assets.open(&path).context("signed first-run asset missing")
    };
    if open(INDEX).is_err() {
        return Ok(None); // Existing developer builds still support bundle import.
    }
    let raw = app.activity_as_ptr().cast();
    let native_dir = JavaVM::singleton()?.attach_current_thread_for_scope(|env| -> Result<_> {
        // SAFETY: NativeActivity owns this global reference for the call.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let info = env
            .call_method(
                &activity,
                jni_str!("getApplicationInfo"),
                jni_sig!("()Landroid/content/pm/ApplicationInfo;"),
                &[],
            )?
            .l()?;
        let native = env
            .get_field(
                &info,
                jni_str!("nativeLibraryDir"),
                jni_sig!("Ljava/lang/String;"),
            )?
            .l()?;
        let native: JString = env.cast_local::<JString>(native)?;
        Ok(PathBuf::from(native.try_to_string(env)?))
    })?;
    stage(slot.scratch(), &native_dir, open, cancelled).map(Some)
}
