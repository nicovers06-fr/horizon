//! Bridge between the Android first-run UI and the cancellable Rust worker.
use crate::first_run_worker::{self, Stage, Worker};
use android_activity::{AndroidApp, MainEvent, PollEvent};
use anyhow::Result;
use horizon_game::SoloPaths;
use jni::{JavaVM, jni_sig, jni_str, objects::JObject, refs::Global};
use std::{path::Path, sync::mpsc::TryRecvError, time::Duration};

pub(crate) fn prepare(
    app: &AndroidApp,
    private: &Path,
    lifecycle: &mut crate::android_flat::LaunchLifecycle,
) -> Result<Option<SoloPaths>> {
    call(app, Ui::Show)?;
    let mut worker = None::<Worker>;
    let mut cancel_requested = false;
    let mut failed_stage = 1;
    loop {
        // Keep NativeActivity responsive even when the real preparation takes minutes.
        let mut closed = false;
        app.poll_events(Some(Duration::from_millis(75)), |event| {
            if let PollEvent::Main(event) = event {
                match event {
                    MainEvent::InitWindow { .. } => lifecycle.window = true,
                    MainEvent::TerminateWindow { .. } => lifecycle.window = false,
                    MainEvent::GainedFocus => lifecycle.focused = true,
                    MainEvent::LostFocus => lifecycle.focused = false,
                    MainEvent::Resume { .. } => lifecycle.resumed = true,
                    MainEvent::Pause => lifecycle.resumed = false,
                    MainEvent::Destroy => closed = true,
                    _ => {}
                }
            }
        });
        if closed {
            return Ok(None); // dropping the worker cancels and cleans scratch
        }
        match call(app, Ui::Choice)? {
            1 if worker.is_none() => {
                cancel_requested = false;
                failed_stage = 1;
                match first_run_worker::start_authorized(app.clone(), private.to_path_buf()) {
                    Ok(started) => worker = Some(started),
                    Err(error) => {
                        log::warn!("Horizon first run could not start: {error:#}");
                        call(app, Ui::State(6, failed_stage))?;
                    }
                }
            }
            -1 => {
                if let Some(active) = &worker {
                    active.cancel();
                    cancel_requested = true;
                } else {
                    call(app, Ui::State(5, -1))?;
                }
            }
            -2 if worker.is_none() => return Ok(None),
            _ => {}
        }
        if let Some(active) = &worker {
            // Coalesce progress and always process terminal events, even after
            // an explicit cancel. Hide only after a validated slot was published.
            let mut display = None;
            let mut completed = false;
            for _ in 0..64 {
                match active.events.try_recv() {
                    Ok(Stage::ReadPackage) => {
                        failed_stage = 1;
                        display = Some((1, -1));
                    }
                    Ok(Stage::BeginDownload) => {
                        failed_stage = 2;
                        display = Some((2, -1));
                    }
                    Ok(Stage::Download(bytes)) => {
                        failed_stage = 2;
                        let percent = if bytes.total_bytes > 0 {
                            (bytes.verified_bytes.saturating_mul(100) / bytes.total_bytes).min(100)
                                as i32
                        } else {
                            -1
                        };
                        display = Some((2, percent));
                    }
                    Ok(Stage::Prepare(fraction)) => {
                        failed_stage = 3;
                        display = Some((3, (fraction.clamp(0.0, 1.0) * 100.0) as i32));
                    }
                    Ok(Stage::Verify) => {
                        failed_stage = 4;
                        display = Some((4, -1));
                    }
                    Ok(Stage::Ready(Ok(paths))) => {
                        call(app, Ui::Hide)?;
                        return Ok(Some(paths));
                    }
                    Ok(Stage::Ready(Err(error))) => {
                        log::warn!("Horizon first run halted: {error:#}");
                        completed = true;
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        completed = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
            if completed {
                worker = None;
                call(
                    app,
                    if cancel_requested {
                        Ui::State(5, -1)
                    } else {
                        Ui::State(6, failed_stage)
                    },
                )?;
            } else if let Some((stage, percent)) = display
                && !cancel_requested
            {
                call(app, Ui::State(stage, percent))?;
            }
        }
    }
}

/// Keep processing NativeActivity events until the panel exits or the player
/// starts the separate immersive activity. The panel never talks to OpenXR.
pub(crate) fn offer_immersive(app: &AndroidApp) -> Result<bool> {
    if call(app, Ui::OfferImmersive)? == 0 {
        return Ok(false);
    }
    let mut closed = false;
    while !closed {
        app.poll_events(None, |event| {
            if matches!(event, PollEvent::Main(MainEvent::Destroy)) {
                closed = true;
            }
        });
    }
    Ok(true)
}

pub(crate) fn close_flat_solo(app: &AndroidApp) -> Result<()> {
    call(app, Ui::CloseFlatSolo).map(|_| ())
}

enum Ui {
    Show,
    Choice,
    State(i32, i32),
    Hide,
    OfferImmersive,
    CloseFlatSolo,
}

fn call(app: &AndroidApp, action: Ui) -> Result<i32> {
    use jni::JValue;
    let raw = app.activity_as_ptr().cast();
    JavaVM::singleton()?.attach_current_thread_for_scope(|env| -> Result<i32> {
        // SAFETY: AndroidApp retains the Activity while this scope uses it.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        match action {
            Ui::Show => {
                env.call_method(
                    &activity,
                    jni_str!("horizonShowSetup"),
                    jni_sig!("()V"),
                    &[],
                )?;
            }
            Ui::Choice => {
                return Ok(env
                    .call_method(
                        &activity,
                        jni_str!("horizonSetupChoice"),
                        jni_sig!("()I"),
                        &[],
                    )?
                    .i()?);
            }
            Ui::State(stage, percent) => {
                env.call_method(
                    &activity,
                    jni_str!("horizonSetupState"),
                    jni_sig!("(II)V"),
                    &[JValue::Int(stage), JValue::Int(percent)],
                )?;
            }
            Ui::OfferImmersive => {
                let shown = env
                    .call_method(
                        &activity,
                        jni_str!("horizonOfferImmersive"),
                        jni_sig!("()Z"),
                        &[],
                    )?
                    .z()?;
                return Ok(i32::from(shown));
            }
            Ui::CloseFlatSolo => {
                env.call_method(
                    &activity,
                    jni_str!("horizonCloseFlatSolo"),
                    jni_sig!("()V"),
                    &[],
                )?;
            }
            Ui::Hide => {
                env.call_method(
                    &activity,
                    jni_str!("horizonHideSetup"),
                    jni_sig!("()V"),
                    &[],
                )?;
            }
        }
        Ok(0)
    })
}
