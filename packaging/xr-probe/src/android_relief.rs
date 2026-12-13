//! Play bundled, original sounds through Android on both phone and headset.
use std::cell::RefCell;

use android_activity::AndroidApp;
use anyhow::{Result, ensure};
use jni::{
    JavaVM, jni_sig, jni_str,
    objects::{JObject, JValue},
    refs::Global,
};

const MATERIALS: [&str; 5] = ["stone", "gravel", "grass", "sand", "wood"];
const ACTIONS: [&str; 3] = ["step", "place", "break"];

struct Audio {
    pool: Global<JObject<'static>>,
    ids: [i32; 45],
    take: usize,
}

thread_local! {
    static AUDIO: RefCell<Option<Audio>> = const { RefCell::new(None) };
}

pub(crate) struct Session;

impl Session {
    pub(crate) fn load(app: &AndroidApp) -> Result<Self> {
        let vm = JavaVM::singleton()?;
        let audio = vm.attach_current_thread_for_scope(|env| -> Result<_> {
            let raw = app.activity_as_ptr().cast();
            // SAFETY: NativeActivity owns this global reference for this call.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
            let assets = env
                .call_method(&activity, jni_str!("getAssets"), jni_sig!("()Landroid/content/res/AssetManager;"), &[])?
                .l()?;
            // STREAM_MUSIC (3); use Android's bundled Vorbis decoder & low-latency pool.
            let pool = env.new_object(jni_str!("android/media/SoundPool"), jni_sig!("(III)V"),
                &[JValue::Int(4), JValue::Int(3), JValue::Int(0)])?;
            let result = (|| -> Result<_> {
                let mut ids = [0; 45];
                for (m, material) in MATERIALS.iter().enumerate() {
                    for (a, action) in ACTIONS.iter().enumerate() {
                        for i in 0..3 {
                            let path = env.new_string(format!("relief/sounds/blocks/{material}/{action}{}.ogg", i + 1))?;
                            let file = env.call_method(&assets, jni_str!("openFd"),
                                jni_sig!("(Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;"),
                                &[JValue::Object(path.as_ref())])?.l()?;
                            let id = env.call_method(&pool, jni_str!("load"),
                                jni_sig!("(Landroid/content/res/AssetFileDescriptor;I)I"),
                                &[JValue::Object(&file), JValue::Int(1)]);
                            env.call_method(&file, jni_str!("close"), jni_sig!("()V"), &[])?;
                            ids[(m * 3 + a) * 3 + i] = id?.i()?;
                            ensure!(ids[(m * 3 + a) * 3 + i] != 0, "could not load Relief sound");
                        }
                    }
                }
                Ok(Audio { pool: env.new_global_ref(&pool)?, ids, take: 0 })
            })();
            if result.is_err() {
                let _ = env.exception_clear();
                let _ = env.call_method(&pool, jni_str!("release"), jni_sig!("()V"), &[]);
            }
            result
        })?;
        AUDIO.with(|state| state.replace(Some(audio)));
        Ok(Self)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(audio) = AUDIO.with(|state| state.take()) {
            let _ = JavaVM::singleton().and_then(|vm| {
                vm.attach_current_thread_for_scope(|env| {
                    env.call_method(&audio.pool, jni_str!("release"), jni_sig!("()V"), &[])?;
                    Ok(())
                })
            });
        }
    }
}

pub(crate) fn play(block: u16, action: usize) {
    use crate::{preview_registry::*, preview_shapes::*};
    let material = match block {
        0 | 1 => 2,
        2 => 1,
        LOG_Y | LOG_X | LOG_Z | OAK_PLANKS | CRAFTING_TABLE | OAK_SLAB_BOTTOM | OAK_SLAB_TOP
        | OAK_SLAB_DOUBLE => 4,
        _ => 0,
    };
    AUDIO.with(|state| {
        let mut state = state.borrow_mut();
        let Some(audio) = state.as_mut() else { return };
        let id = audio.ids[(material * 3 + action) * 3 + audio.take];
        audio.take = (audio.take + 1) % 3;
        let volume = if action == 0 { 0.32 } else { 0.72 };
        let _ = JavaVM::singleton().and_then(|vm| {
            vm.attach_current_thread_for_scope(|env| {
                env.call_method(
                    &audio.pool,
                    jni_str!("play"),
                    jni_sig!("(IFFIIF)I"),
                    &[
                        JValue::Int(id),
                        JValue::Float(volume),
                        JValue::Float(volume),
                        JValue::Int(1),
                        JValue::Int(0),
                        JValue::Float(1.),
                    ],
                )?;
                Ok(())
            })
        });
    });
}
