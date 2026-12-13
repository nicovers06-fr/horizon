//! Android's standard Open with / Share handoff, with an OS-granted content URI.
use std::{fs::File, os::fd::FromRawFd, path::PathBuf};

use android_activity::AndroidApp;
#[cfg(not(feature = "horizon-live-solo"))]
use anyhow::Context;
use anyhow::{Result, ensure};
use jni::{
    JavaVM, jni_sig, jni_str,
    objects::{JObject, JString, JValue},
    refs::Global,
};

#[cfg(not(feature = "horizon-live-solo"))]
use crate::preview_zip::TempPreview;

#[cfg(not(feature = "horizon-live-solo"))]
pub(crate) fn import(app: &AndroidApp) -> Result<Option<TempPreview>> {
    shared_file(app)?
        .map(|(file, path)| TempPreview::load(file, &path))
        .transpose()
}

pub(crate) fn shared_file(app: &AndroidApp) -> Result<Option<(File, PathBuf)>> {
    let vm = JavaVM::singleton()?;
    vm.attach_current_thread_for_scope(|env| -> Result<_> {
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
        let mut uri = match action.try_to_string(env)?.as_str() {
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
        if uri.is_null() {
            let clip = env
                .call_method(
                    &intent,
                    jni_str!("getClipData"),
                    jni_sig!("()Landroid/content/ClipData;"),
                    &[],
                )?
                .l()?;
            if !clip.is_null() {
                let count = env
                    .call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?
                    .i()?;
                ensure!(count == 1, "expected exactly one shared preview");
                let item = env
                    .call_method(
                        &clip,
                        jni_str!("getItemAt"),
                        jni_sig!("(I)Landroid/content/ClipData$Item;"),
                        &[JValue::Int(0)],
                    )?
                    .l()?;
                uri = env
                    .call_method(
                        &item,
                        jni_str!("getUri"),
                        jni_sig!("()Landroid/net/Uri;"),
                        &[],
                    )?
                    .l()?;
            }
        }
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
        ensure!(
            scheme.try_to_string(env)? == "content",
            "expected a shared content URI"
        );
        // The resolver enforces the OS read grant, including ClipData grants
        // and grants installed by the file manager outside Intent flags.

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
    })
}

/// Report the actual result of the Android share handoff, not just app launch.
#[cfg(not(feature = "horizon-live-solo"))]
pub(crate) fn notice(app: &AndroidApp, preview: Option<&TempPreview>) {
    let dimensions = preview.and_then(|map| {
        crate::region_preview::DiskPreview::open(map.path())
            .ok()
            .flatten()
    });
    let layout = dimensions
        .as_ref()
        .map(|map| (map.grid.is_some(), map.rows.is_some()));
    toast(app, move |french| match (french, layout) {
        (true, Some((true, _))) => "Carte importée · chargement sur deux axes",
        (true, Some((false, true))) => "Carte en bande importée · longueur uniquement",
        (true, Some((false, false))) => "Petit aperçu fixe importé",
        (true, None) => "ZIP non ouvert · retour à l’arène",
        (false, Some((true, _))) => "Map imported · two-axis streaming",
        (false, Some((false, true))) => "Strip map imported · length only",
        (false, Some((false, false))) => "Small static preview imported",
        (false, None) => "ZIP could not be opened · showing arena",
    });
}

#[cfg(not(feature = "horizon-live-solo"))]
pub(crate) fn editable_path(app: &AndroidApp) -> Result<PathBuf> {
    Ok(app
        .internal_data_path()
        .context("missing private Android storage")?
        .join("horizon-xr-editable-anvil"))
}

#[cfg(not(feature = "horizon-live-solo"))]
pub(crate) fn editable_notice(app: &AndroidApp, installed: bool) {
    toast(app, move |french| match (french, installed) {
        (true, true) => "Copie éditable · pose ou casse de la pierre",
        (false, true) => "Editable copy · place or break stone",
        (true, false) => "Copie non importée · sauvegarde précédente intacte",
        (false, false) => "Copy not imported · existing save unchanged",
    });
}

pub(crate) fn demo_save_fault(app: &AndroidApp) {
    toast(app, |french| {
        if french {
            "Sauvegarde indisponible · terrain généré en lecture seule"
        } else {
            "Save unavailable · generated terrain is read-only"
        }
    });
}

pub(crate) fn inventory_save_fault(app: &AndroidApp) {
    toast(app, |french| {
        if french {
            "Sauvegarde du sac indisponible · contenu protégé"
        } else {
            "Inventory save unavailable · contents protected"
        }
    });
}

#[cfg(feature = "horizon-live-solo")]
pub(crate) fn solo_launch_fault(app: &AndroidApp) {
    toast(app, |french| {
        if french {
            "Solo Horizon : ressources et copie du monde requises"
        } else {
            "Horizon solo: prepared resources and world copy required"
        }
    });
}

#[cfg(feature = "horizon-live-solo")]
pub(crate) fn solo_bundle_fault(app: &AndroidApp) {
    toast(app, |french| {
        if french {
            "ZIP solo refusé · sauvegarde existante non remplacée"
        } else {
            "Solo ZIP rejected · existing save not replaced"
        }
    });
}

pub(crate) fn xr_launch_fault(app: &AndroidApp, code: &'static str) {
    toast(app, move |french| match (french, code) {
        (true, "SOLO01") => "SOLO01 · Le monde local ne démarre pas",
        (false, "SOLO01") => "SOLO01 · The local world did not start",
        (true, "XR00") => "XR00 · L’activité VR ne répond pas",
        (true, "XR01") => "XR01 · La session OpenXR ne démarre pas",
        (true, "XR02") => "XR02 · Le casque n’affiche pas la scène",
        (true, "XR03") => "XR03 · Position du casque non disponible",
        (true, _) => "XR04 · Échec de démarrage OpenXR",
        (false, "XR00") => "XR00 · The VR activity did not resume",
        (false, "XR01") => "XR01 · The OpenXR session did not start",
        (false, "XR02") => "XR02 · No visible frame requested by the headset",
        (false, "XR03") => "XR03 · Headset tracking is not available",
        (false, _) => "XR04 · OpenXR startup failed",
    });
}

fn toast(app: &AndroidApp, message: impl FnOnce(bool) -> &'static str + Send + 'static) {
    let owned = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let show = || -> Result<()> {
            JavaVM::singleton()?.attach_current_thread_for_scope(|env| -> Result<()> {
                let raw = owned.activity_as_ptr().cast();
                // SAFETY: NativeActivity owns this reference while the callback is queued.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
                let locale = env.call_static_method(
                    jni_str!("java/util/Locale"), jni_str!("getDefault"),
                    jni_sig!("()Ljava/util/Locale;"), &[],
                )?.l()?;
                let lang = env.call_method(&locale, jni_str!("getLanguage"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
                let lang: JString = env.cast_local::<JString>(lang)?;
                let french = lang.try_to_string(env)? == "fr";
                let text = env.new_string(message(french))?;
                let toast = env.call_static_method(
                    jni_str!("android/widget/Toast"), jni_str!("makeText"),
                    jni_sig!("(Landroid/content/Context;Ljava/lang/CharSequence;I)Landroid/widget/Toast;"),
                    &[JValue::Object(activity.as_ref()), JValue::Object(text.as_ref()), JValue::Int(1)],
                )?.l()?;
                env.call_method(&toast, jni_str!("show"), jni_sig!("()V"), &[])?;
                Ok(())
            })
        };
        if let Err(error) = show() {
            log::warn!("Could not display Android status: {error:#}");
        }
    }));
}
