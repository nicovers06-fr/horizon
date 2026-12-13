//! An exporter-only child process for a launcher-owned, installed Java image.
//! Never point this adapter at a user import or a network-provided executable.

use super::runtime::ExportRuntime;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

/// Runs the preparer's fixed jobs in one native child at a time.
///
/// Only the launcher may supply these paths. The executable and native
/// libraries must come from the installed package, never the downloads cache.
/// The runtime home contains the corresponding image data set up by the launcher.
pub struct ProcessExportRuntime<'a> {
    executable: PathBuf,
    native_dir: PathBuf,
    runtime_home: PathBuf,
    private_work: PathBuf,
    timeout: Duration,
    cancelled: &'a (dyn Fn() -> bool + Sync),
    serial: Mutex<()>,
}

impl<'a> ProcessExportRuntime<'a> {
    pub fn new(
        installed_native_dir: &Path,
        launcher_name: &str,
        runtime_home: &Path,
        private_work: &Path,
        timeout: Duration,
        cancelled: &'a (dyn Fn() -> bool + Sync),
    ) -> Result<Self, String> {
        fn directory(path: &Path) -> Result<PathBuf, String> {
            let path = path.canonicalize().map_err(|e| e.to_string())?;
            if !path.is_dir() {
                return Err("expected a Java launcher directory".into());
            }
            Ok(path)
        }

        if launcher_name.is_empty()
            || matches!(launcher_name, "." | "..")
            || launcher_name.contains(['/', '\\', ':', '\0'])
            || timeout.is_zero()
        {
            return Err("invalid installed Java launcher configuration".into());
        }
        let native_dir = directory(installed_native_dir)?;
        let executable = native_dir.join(launcher_name);
        let kind = fs::symlink_metadata(&executable).map_err(|e| e.to_string())?;
        if !kind.is_file() || kind.file_type().is_symlink() {
            return Err("Java launcher must be a regular installed file".into());
        }
        let private_work = directory(private_work)?;
        let runtime_home = directory(runtime_home)?;
        if executable.starts_with(&private_work) || !runtime_home.starts_with(&private_work) {
            return Err("separate installed Java code from private runtime work".into());
        }
        Ok(Self {
            executable,
            native_dir,
            runtime_home,
            private_work,
            timeout,
            cancelled,
            serial: Mutex::new(()),
        })
    }

    fn spawn_job(&self, args: &[String], cwd: &Path, log: &File) -> Result<ExitStatus, String> {
        let cwd = cwd.canonicalize().map_err(|e| e.to_string())?;
        if !cwd.is_dir() || !cwd.starts_with(&self.private_work) {
            return Err("Java export working directory is outside private preparation".into());
        }
        let _slot = self
            .serial
            .lock()
            .map_err(|_| "Java export lock poisoned")?;
        if (self.cancelled)() {
            return Err("Java export cancelled".into());
        }

        let out = log.try_clone().map_err(|e| e.to_string())?;
        let err = log.try_clone().map_err(|e| e.to_string())?;
        let mut child = Command::new(&self.executable)
            .current_dir(&cwd)
            .env_clear()
            .env("JAVA_HOME", &self.runtime_home)
            .env("HOME", &self.private_work)
            .env("TMPDIR", &cwd)
            .env("LD_LIBRARY_PATH", &self.native_dir)
            .arg("-Xshare:off")
            .arg("-Djava.awt.headless=true")
            .arg(format!("-Djava.io.tmpdir={}", cwd.display()))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .spawn()
            .map_err(|e| format!("could not start installed Java: {e}"))?;
        let deadline = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => {}
                Err(error) => {
                    let _ = stop(&mut child);
                    return Err(format!("could not wait for installed Java: {error}"));
                }
            }
            let reason = if (self.cancelled)() {
                Some("Java export cancelled")
            } else if deadline.elapsed() >= self.timeout {
                Some("Java export timed out")
            } else {
                None
            };
            if let Some(reason) = reason {
                stop(&mut child).map_err(|e| format!("{reason}; could not stop child: {e}"))?;
                return Err(reason.into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}

fn stop(child: &mut Child) -> io::Result<()> {
    // The isolated worker has no shell or process tree; the export completes or
    // this exact child is stopped and reaped before the serial slot is released.
    if let Err(error) = child.kill() {
        if child.try_wait()?.is_none() {
            return Err(error);
        }
    }
    child.wait().map(|_| ())
}

impl ExportRuntime for ProcessExportRuntime<'_> {
    fn verify_version(&self, major: i64) -> Result<(), String> {
        let mut n = 0u16;
        let (log, path) = loop {
            let path = self
                .private_work
                .join(format!("java-version-{}-{n}.log", std::process::id()));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(log) => break (log, path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 128 => n += 1,
                Err(e) => return Err(e.to_string()),
            }
        };
        let status = self.spawn_job(&["-version".into()], &self.private_work, &log);
        drop(log);
        let result = (|| {
            if !status?.success() {
                return Err("installed Java version probe failed".into());
            }
            use io::Read;
            let mut output = String::new();
            File::open(&path)
                .and_then(|f| f.take(4096).read_to_string(&mut output))
                .map_err(|e| e.to_string())?;
            let got = output.lines().find_map(|line| {
                let version = line
                    .strip_prefix("openjdk version \"")
                    .or_else(|| line.strip_prefix("java version \""))?
                    .split('"')
                    .next()?;
                version.split(['.', '-', '+']).next()?.parse::<i64>().ok()
            });
            if got != Some(major) {
                return Err(format!("expected installed Java {major}, found {got:?}"));
            }
            Ok(())
        })();
        let _ = fs::remove_file(path);
        result
    }

    fn compile(&self, _: i64, _: &[String], _: &Path, _: &File) -> Result<(), String> {
        Err("the installed Android runtime needs Horizon's verified precompiled exporters".into())
    }

    fn execute(&self, args: &[String], cwd: &Path, log: &File) -> Result<(), String> {
        let status = self.spawn_job(args, cwd, log)?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("export Java process returned {status}"))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::PermissionsExt,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn fixture() -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "horizon-process-export-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let native = root.join("installed");
        let work = root.join("work");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&native).unwrap();
        fs::create_dir(&work).unwrap();
        let launcher = native.join("java-test");
        fs::write(&launcher, b"#!/bin/sh\ncase \"$4\" in\n-version) echo 'openjdk version \"25.0.5\"' >&2;;\nfail) exit 19;;\nloop) while :; do :; done;;\n*) printf 'cwd=%s arg=%s\\n' \"$PWD\" \"$4\";;\nesac\n").unwrap();
        fs::set_permissions(launcher, fs::Permissions::from_mode(0o700)).unwrap();
        (root, native, work)
    }

    #[test]
    fn version_exit_and_private_cwd() {
        let (root, native, work) = fixture();
        let run = ProcessExportRuntime::new(
            &native,
            "java-test",
            &work,
            &work,
            Duration::from_secs(2),
            &|| false,
        )
        .unwrap();
        run.verify_version(25).unwrap();
        assert!(run
            .verify_version(24)
            .unwrap_err()
            .contains("expected installed Java 24"));
        let path = work.join("export.log");
        let log = File::create(&path).unwrap();
        run.execute(&["with spaces".into()], &work, &log).unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .ends_with("arg=with spaces\n"));
        assert!(run
            .execute(&["fail".into()], &work, &log)
            .unwrap_err()
            .contains("19"));
        assert!(run
            .execute(&["never".into()], &root, &log)
            .unwrap_err()
            .contains("outside"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stops_and_restarts_the_same_adapter() {
        let (root, native, work) = fixture();
        let run = ProcessExportRuntime::new(
            &native,
            "java-test",
            &work,
            &work,
            Duration::from_millis(250),
            &|| false,
        )
        .unwrap();
        let log = File::create(work.join("export.log")).unwrap();
        assert!(run
            .execute(&["loop".into()], &work, &log)
            .unwrap_err()
            .contains("timed out"));
        run.verify_version(25).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
