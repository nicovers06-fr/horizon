//! Prepare a real solo slot from a signed runtime and explicitly authorized
//! inputs. No work occurs unless a launcher calls this off its render thread.
use crate::{first_run_payload::Payload, solo_slot::SoloSlot};
use anyhow::{Context, Result, ensure};
use horizon_game::SoloPaths;
use horizon_prepare::{Options, runtime_process::ProcessExportRuntime};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub(crate) enum Stage {
    ReadPackage,
    BeginDownload,
    Download(horizon_prepare::official_inputs::InputProgress),
    Prepare(f32),
    Verify,
    Ready(Result<SoloPaths>),
}

pub(crate) struct Worker {
    cancelled: Arc<AtomicBool>,
    pub events: Receiver<Stage>,
}

impl Worker {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Call only after the player has explicitly agreed to first-run acquisition.
/// This worker is not implicit at startup, and has no access to shared storage.
#[cfg(target_os = "android")]
pub(crate) fn start_authorized(
    app: android_activity::AndroidApp,
    app_private: PathBuf,
) -> Result<Worker> {
    start(
        app_private,
        move |slot, cancelled| {
            crate::first_run_payload::stage_android(&app, slot, cancelled)?
                .context("this build has no signed first-run kit")
        },
        |root, manifest, destination, stop, report| {
            let bytes = fs::read(root.join("research-lock.json"))?;
            horizon_prepare::official_https::acquire(&bytes, manifest, destination, stop, report)?;
            Ok(())
        },
    )
}

// Separate verified inputs from the transactional world slot. The manifest
// fingerprint pins the asset index and the rest of the input plan. Every
// reuse still passes through OfficialInputs verification.
fn download_directory(root: &Path, manifest: &str) -> Result<PathBuf> {
    ensure!(
        manifest.len() == 40 && manifest.bytes().all(|c| b"0123456789abcdef".contains(&c)),
        "invalid official input manifest fingerprint"
    );
    let root = root.canonicalize()?;
    let directory = root.join(format!(".horizon-solo-download-{manifest}"));
    match fs::create_dir(&directory) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error.into()),
    }
    ensure!(
        fs::symlink_metadata(&directory)?.is_dir(),
        "private download cache must be a plain directory"
    );
    Ok(directory)
}

fn start(
    app_private: PathBuf,
    stage_package: impl FnOnce(&SoloSlot, &dyn Fn() -> bool) -> Result<Payload> + Send + 'static,
    acquire: impl FnOnce(
        &Path,
        &str,
        &Path,
        &dyn Fn() -> bool,
        &dyn Fn(horizon_prepare::official_inputs::InputProgress),
    ) -> Result<()>
    + Send
    + 'static,
) -> Result<Worker> {
    let (send, events) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    thread::Builder::new()
        .name("horizon-first-run".into())
        .spawn(move || {
            // Deadline also bounds repeated acquisition operations and JVM exports.
            // One outstanding network read or an in-process preparation step may
            // finish before it notices cancellation; publication always checks it.
            let started = Instant::now();
            let stop = || {
                flag.load(Ordering::Acquire) || started.elapsed() >= Duration::from_secs(30 * 60)
            };
            let notify = |step| {
                let _ = send.send(step);
            };
            let result = (|| {
                ensure!(!stop(), "first-run preparation cancelled");
                let slot = SoloSlot::new(&app_private)?;
                notify(Stage::ReadPackage);
                let payload = stage_package(&slot, &stop)?;
                ensure!(!stop(), "first-run preparation cancelled");
                notify(Stage::BeginDownload);
                let lock = horizon_prepare::artifacts::Lock::read(&payload.exporters)
                    .map_err(anyhow::Error::msg)?;
                let manifest = lock
                    .json
                    .get("minecraft")
                    .and_then(|v| v.get("manifest_sha1"))
                    .and_then(horizon_prepare::pyjson::Value::as_str)
                    .context("signed first-run kit has no version manifest pin")?;
                let _writer =
                    crate::private_save::lock(&app_private, ".horizon-solo-download.lock")?;
                let download = download_directory(&app_private, manifest)?;
                acquire(&payload.exporters, manifest, &download, &stop, &|p| {
                    notify(Stage::Download(p));
                })
                .context("could not acquire verified first-run inputs")?;
                ensure!(!stop(), "first-run preparation cancelled");

                notify(Stage::Prepare(0.0));
                let executable = payload
                    .java
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .context("signed first-run kit has no installed Java launcher")?;
                let runtime = ProcessExportRuntime::new(
                    &payload.native_dir,
                    executable,
                    &payload.java_home,
                    slot.scratch(),
                    Duration::from_secs(300),
                    &stop,
                )
                .map_err(anyhow::Error::msg)?;
                let resources = slot.ready().join("resources");
                let options = Options {
                    root: payload.exporters,
                    import: true,
                    minecraft_dir: Some(download.join("minecraft")),
                    server_jar: Some(download.join("server.jar")),
                    java_home: None,
                    inputs: Default::default(),
                    output: Some(resources.clone()),
                };
                let result = horizon_prepare::prepare_with_runtime(
                    &options,
                    &|_| {},
                    &|fraction| notify(Stage::Prepare(fraction)),
                    &runtime,
                )
                .map_err(anyhow::Error::msg)?;
                ensure!(result == resources, "unexpected resource output");
                notify(Stage::Verify);
                ensure!(
                    fs::symlink_metadata(resources.join(horizon_prepare::STAMP))?.is_file(),
                    "preparer did not complete"
                );
                SoloPaths::first_world(&resources, slot.ready(), "fixture")?;
                ensure!(!stop(), "first-run preparation cancelled");
                let ready = slot.publish()?;
                let paths = SoloPaths::first_world(&ready.join("resources"), &ready, "fixture")?;
                // Only discard verified downloads after the world is published.
                // Best-effort: a cleanup failure must not mask a ready world.
                let _ = fs::remove_dir_all(&download);
                Ok(paths)
            })();
            notify(Stage::Ready(result));
        })?;
    Ok(Worker { cancelled, events })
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

    fn private() -> Temp {
        let mut name = [0; 16];
        getrandom::fill(&mut name).unwrap();
        let root = std::env::temp_dir().join(format!(
            "horizon-worker-test-{:032x}",
            u128::from_le_bytes(name)
        ));
        fs::create_dir(&root).unwrap();
        Temp(root)
    }

    fn finished(worker: &Worker) -> Result<SoloPaths> {
        loop {
            if let Stage::Ready(result) =
                worker.events.recv_timeout(Duration::from_secs(5)).unwrap()
            {
                return result;
            }
        }
    }

    #[test]
    fn cancellation_during_setup_cleans_up_without_downloading() {
        let root = private();
        let worker = start(
            root.0.clone(),
            |slot, cancelled| {
                fs::write(slot.scratch().join("partial"), b"remove this")?;
                while !cancelled() {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(io::Error::from(io::ErrorKind::Interrupted).into())
            },
            |_, _, _, _, _| panic!("cancelled setup must not acquire inputs"),
        )
        .unwrap();
        assert!(matches!(
            worker.events.recv_timeout(Duration::from_secs(5)).unwrap(),
            Stage::ReadPackage
        ));
        worker.cancel();
        assert!(finished(&worker).is_err());
        assert!(fs::read_dir(&root.0).unwrap().next().is_none());
    }

    #[test]
    fn a_private_existing_slot_is_never_replaced_or_repaired() {
        let root = private();
        let world = root.0.join("horizon-solo");
        fs::create_dir(&world).unwrap();
        fs::write(world.join("save"), b"keep").unwrap();
        let worker = start(
            root.0.clone(),
            |_, _| panic!("must not stage over existing saves"),
            |_, _, _, _, _| panic!("must not acquire inputs over existing saves"),
        )
        .unwrap();
        assert!(finished(&worker).is_err());
        assert_eq!(fs::read(world.join("save")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
    #[test]
    fn new_worker_reuses_only_verified_downloads_after_interruption() {
        use horizon_prepare::official_inputs::OfficialInputs;
        use std::{
            io::{Cursor, Read},
            sync::Mutex,
        };

        struct CutOff(bool);
        impl Read for CutOff {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.0 {
                    return Err(io::Error::from(io::ErrorKind::ConnectionReset));
                }
                self.0 = true;
                buf[0] = b'j';
                Ok(1)
            }
        }

        const LOCK: &[u8] = br#"{"minecraft":{"version":"26.3","java_major":25,"manifest_sha1":"c346bd0179d666331fad38fb657c9e4db5741940","accepted_asset_index_sha1":["62ea787c1f800c091b98678b050453a5ae59d7bc"],"client_sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","server_sha1":"f92e777f4341930bad9b2422283c4680d00dbc06"}}"#;
        const MANIFEST: &[u8] = br#"{"id":"26.3","assetIndex":{"id":"34","url":"https://piston-meta.mojang.com/index.json","sha1":"62ea787c1f800c091b98678b050453a5ae59d7bc","size":14},"downloads":{"client":{"url":"https://piston-data.mojang.com/client.jar","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3},"server":{"url":"https://piston-data.mojang.com/server.jar","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3}},"libraries":[{"downloads":{"artifact":{"url":"https://libraries.minecraft.net/lib.jar","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3,"path":"org/example/lib.jar"}}}]}"#;
        const INDEX: &[u8] = br#"{"objects":{}}"#;
        const PIN: &str = "c346bd0179d666331fad38fb657c9e4db5741940";
        let root = private();
        let launch = |fail_server: bool, requests: Arc<Mutex<Vec<String>>>| {
            start(
                root.0.clone(),
                |slot, _| {
                    let exporters = slot.scratch().join("exporters");
                    fs::create_dir(&exporters)?;
                    fs::write(exporters.join("research-lock.json"), LOCK)?;
                    Ok(Payload {
                        exporters,
                        java: "unused".into(),
                        native_dir: slot.scratch().into(),
                        java_home: slot.scratch().into(),
                    })
                },
                move |_, pin, cache, stop, report| {
                    assert_eq!(pin, PIN);
                    OfficialInputs::acquire(
                        LOCK,
                        pin,
                        cache,
                        |url| {
                            requests.lock().unwrap().push(url.to_owned());
                            let body = if url.ends_with("/26.3.json") {
                                MANIFEST
                            } else if url.ends_with("/index.json") {
                                INDEX
                            } else if fail_server && url.ends_with("/server.jar") {
                                return Ok(Box::new(CutOff(false)));
                            } else {
                                b"jar"
                            };
                            Ok(Box::new(Cursor::new(body)))
                        },
                        stop,
                        report,
                    )?;
                    // Stop here: the test verifies the real worker's acquisition,
                    // not the JVM exporter, without publishing an incomplete world.
                    Err(anyhow::anyhow!("verified download test complete"))
                },
            )
            .unwrap()
        };
        let initial_requests = Arc::new(Mutex::new(Vec::new()));
        let first = launch(true, initial_requests.clone());
        assert_eq!(
            finished(&first)
                .unwrap_err()
                .downcast_ref::<io::Error>()
                .unwrap()
                .kind(),
            io::ErrorKind::ConnectionReset
        );
        let cache = download_directory(&root.0, PIN).unwrap();
        assert!(!cache.join("server.jar").exists());
        assert!(
            initial_requests
                .lock()
                .unwrap()
                .iter()
                .any(|url| url.ends_with("/client.jar"))
        );
        let client = cache.join("minecraft/versions/26.3/26.3.jar");
        assert_eq!(fs::read(client).unwrap(), b"jar");
        let lib = cache.join("minecraft/libraries/org/example/lib.jar");
        fs::write(&lib, b"bad").unwrap();
        let resumed_requests = Arc::new(Mutex::new(Vec::new()));
        let second = launch(false, resumed_requests.clone());
        assert!(
            format!("{:#}", finished(&second).unwrap_err())
                .contains("verified download test complete")
        );
        let resumed = resumed_requests.lock().unwrap();
        assert_eq!(resumed.len(), 2);
        assert!(resumed.iter().any(|url| url.ends_with("/server.jar")));
        assert!(resumed.iter().any(|url| url.ends_with("/lib.jar")));
        assert_eq!(fs::read(lib).unwrap(), b"jar");
        assert!(!root.0.join("horizon-solo").exists());
    }
}
