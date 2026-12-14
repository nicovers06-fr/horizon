//! Write a short diagnostic report to Downloads for a sideloaded test APK.
//! MediaStore owns the file entry; Rust owns the detached descriptor.
use std::{
    fs::File,
    os::fd::FromRawFd,
    time::{SystemTime, UNIX_EPOCH},
};

use android_activity::AndroidApp;
use anyhow::{Result, ensure};
use jni::{
    JavaVM, jni_sig, jni_str,
    objects::{JObject, JValue},
    refs::Global,
};

use crate::startup_trace::StartupTrace;

pub(crate) fn open(app: &AndroidApp) -> Option<StartupTrace<File>> {
    match download(app) {
        Ok(file) => Some(StartupTrace::new(file)),
        Err(error) => {
            log::warn!("Horizon startup trace could not create a Downloads report: {error:#}");
            None
        }
    }
}

fn download(app: &AndroidApp) -> Result<File> {
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    JavaVM::singleton()?.attach_current_thread_for_scope(|env| -> Result<_> {
        let raw = app.activity_as_ptr().cast();
        // SAFETY: NativeActivity owns this global reference while android_main runs.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let resolver = env
            .call_method(
                &activity,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        let collection = env
            .get_static_field(
                jni_str!("android/provider/MediaStore$Downloads"),
                jni_str!("EXTERNAL_CONTENT_URI"),
                jni_sig!("Landroid/net/Uri;"),
            )?
            .l()?;
        let values = env.new_object(
            jni_str!("android/content/ContentValues"),
            jni_sig!("()V"),
            &[],
        )?;
        let name = format!("Horizon-XR-demarrage-{timestamp}.txt");
        for (key, value) in [
            ("_display_name", name.as_str()),
            ("mime_type", "text/plain"),
            ("relative_path", "Download/"),
        ] {
            let key = env.new_string(key)?;
            let value = env.new_string(value)?;
            env.call_method(
                &values,
                jni_str!("put"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(key.as_ref()), JValue::Object(value.as_ref())],
            )?;
        }
        let uri = env
            .call_method(
                &resolver,
                jni_str!("insert"),
                jni_sig!("(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;"),
                &[JValue::Object(&collection), JValue::Object(&values)],
            )?
            .l()?;
        ensure!(!uri.is_null(), "Downloads provider rejected the report");
        let mode = env.new_string("rw")?;
        let parcel = env
            .call_method(
                &resolver,
                jni_str!("openFileDescriptor"),
                jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"),
                &[JValue::Object(&uri), JValue::Object(mode.as_ref())],
            )?
            .l()?;
        ensure!(
            !parcel.is_null(),
            "Downloads provider did not return a file"
        );
        let fd = env
            .call_method(&parcel, jni_str!("detachFd"), jni_sig!("()I"), &[])?
            .i()?;
        ensure!(fd >= 0, "invalid Downloads file descriptor");
        // SAFETY: detachFd transferred unique ownership of this valid descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    })
}
