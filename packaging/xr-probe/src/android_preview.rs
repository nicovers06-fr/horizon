//! Android's standard Open with / Share handoff, with an OS-granted content URI.
use std::{fs::File, os::fd::FromRawFd, path::PathBuf};

use android_activity::AndroidApp;
use anyhow::{Result, ensure};
use jni::{
    JavaVM, jni_sig, jni_str,
    objects::{JObject, JString, JValue},
    refs::Global,
};

use crate::preview_zip::TempPreview;

pub(crate) fn import(app: &AndroidApp) -> Result<Option<TempPreview>> {
    let vm = JavaVM::singleton()?;
    let input = vm.attach_current_thread_for_scope(|env| -> Result<_> {
        let raw_activity = app.activity_as_ptr().cast();
        // SAFETY: android-activity owns this global reference for android_main.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw_activity)? };
        let intent = env
            .call_method(
                &activity,
                jni_str!("getIntent"),
                jni_sig!("()Landroid/content/Intent;"),
                &[],
            )?
            .l()?;
        if intent.is_null() {
            return Ok(None);
        }
        let action = env
            .call_method(
                &intent,
                jni_str!("getAction"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        if action.is_null() {
            return Ok(None);
        }
        let action: JString = env.cast_local::<JString>(action)?;
        let uri = match action.try_to_string(env)?.as_str() {
            "android.intent.action.VIEW" => env
                .call_method(
                    &intent,
                    jni_str!("getData"),
                    jni_sig!("()Landroid/net/Uri;"),
                    &[],
                )?
                .l()?,
            "android.intent.action.SEND" => {
                let key = env.new_string("android.intent.extra.STREAM")?;
                env.call_method(
                    &intent,
                    jni_str!("getParcelableExtra"),
                    jni_sig!("(Ljava/lang/String;)Landroid/os/Parcelable;"),
                    &[JValue::Object(key.as_ref())],
                )?
                .l()?
            }
            _ => return Ok(None),
        };
        ensure!(
            !uri.is_null() && env.is_instance_of(&uri, jni_str!("android/net/Uri"))?,
            "no shared file"
        );
        let scheme = env
            .call_method(
                &uri,
                jni_str!("getScheme"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let scheme: JString = env.cast_local::<JString>(scheme)?;
        let flags = env
            .call_method(&intent, jni_str!("getFlags"), jni_sig!("()I"), &[])?
            .i()?;
        ensure!(
            scheme.try_to_string(env)? == "content" && flags & 1 != 0,
            "missing temporary content read grant"
        );

        let cache = env
            .call_method(
                &activity,
                jni_str!("getCacheDir"),
                jni_sig!("()Ljava/io/File;"),
                &[],
            )?
            .l()?;
        let path = env
            .call_method(
                &cache,
                jni_str!("getAbsolutePath"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let path: JString = env.cast_local::<JString>(path)?;
        let path = PathBuf::from(path.try_to_string(env)?);

        let resolver = env
            .call_method(
                &activity,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        let mode = env.new_string("r")?;
        let descriptor = env
            .call_method(
                &resolver,
                jni_str!("openFileDescriptor"),
                jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"),
                &[JValue::Object(&uri), JValue::Object(mode.as_ref())],
            )?
            .l()?;
        ensure!(!descriptor.is_null(), "cannot open shared preview");
        let fd = env
            .call_method(&descriptor, jni_str!("detachFd"), jni_sig!("()I"), &[])?
            .i()?;
        ensure!(fd >= 0, "invalid shared file descriptor");
        // SAFETY: detachFd transferred exclusive ownership to the caller.
        let file = unsafe { File::from_raw_fd(fd) };
        Ok(Some((file, path)))
    })?;
    input
        .map(|(file, path)| TempPreview::load(file, &path))
        .transpose()
}
