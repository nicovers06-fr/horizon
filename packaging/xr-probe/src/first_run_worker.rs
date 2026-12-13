//! Prepare a real solo slot from a signed runtime and explicitly authorized
//! inputs. No work occurs unless a launcher calls this off its render thread.
use crate::{first_run_payload::Payload, solo_slot::SoloSlot};
use anyhow::{Context, Result, ensure};
use horizon_game::SoloPaths;
use horizon_prepare::{Options, runtime_process::ProcessExportRuntime};
use std::{
    fs,
    path::Path,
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
    app_private: std::path::PathBuf,
) -> Result<Worker> {
    start(
        app_private,
        move |slot, cancelled| {
            crate::first_run_payload::stage_android(&app, slot, cancelled)?
                .context("this build has no signed first-run kit")
        },
        |root, destination, stop, report| {
            let lock = horizon_prepare::artifacts::Lock::read(root).map_err(anyhow::Error::msg)?;
            let manifest = lock
                .json
                .get("minecraft")
                .and_then(|v| v.get("manifest_sha1"))
                .and_then(horizon_prepare::pyjson::Value::as_str)
                .context("signed first-run kit has no version manifest pin")?;
            let bytes = fs::read(root.join("research-lock.json"))?;
            horizon_prepare::official_https::acquire(&bytes, manifest, destination, stop, report)?;
            Ok(())
        },
    )
}

fn start(
    app_private: std::path::PathBuf,
    stage_package: impl FnOnce(&SoloSlot, &dyn Fn() -> bool) -> Result<Payload> + Send + 'static,
    acquire: impl FnOnce(
        &Path,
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
                let download = slot.scratch().join("download");
                fs::create_dir(&download)?;
                notify(Stage::BeginDownload);
                acquire(&payload.exporters, &download, &stop, &|p| {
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
                Ok(SoloPaths::first_world(
                    &ready.join("resources"),
                    &ready,
                    "fixture",
                )?)
            })();
            notify(Stage::Ready(result));
        })?;
    Ok(Worker { cancelled, events })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io, path::PathBuf};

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
            |_, _, _, _| panic!("cancelled setup must not acquire inputs"),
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
            |_, _, _, _| panic!("must not acquire inputs over existing saves"),
        )
        .unwrap();
        assert!(finished(&worker).is_err());
        assert_eq!(fs::read(world.join("save")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
}
