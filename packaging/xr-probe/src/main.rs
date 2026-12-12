#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[cfg(feature = "horizon-mesh-probe")]
    let preview = std::env::var_os("HORIZON_XR_PREVIEW").map(std::path::PathBuf::from);
    #[cfg(feature = "horizon-mesh-probe")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--check-preview")
    {
        let dir = preview
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("set HORIZON_XR_PREVIEW"))?;
        horizon_xr_probe::check_preview(dir)?;
        println!("Horizon XR region preview OK");
        return Ok(());
    }

    #[cfg(feature = "horizon-mesh-probe")]
    if let Some(arg) = std::env::args_os().nth(1)
        && arg == "--check-preview-zip"
    {
        let path = std::env::args_os()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("supply a Horizon preview ZIP"))?;
        horizon_xr_probe::check_preview_zip(std::path::Path::new(&path))?;
        println!("Horizon XR preview ZIP OK");
        return Ok(());
    }

    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    #[cfg(feature = "horizon-chunk-probe")]
    let save = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })
        .ok_or_else(|| anyhow::anyhow!("set XDG_DATA_HOME or HOME to locate the XR arena save"))?
        .join("horizon-xr-world")
        .join("region");
    horizon_xr_probe::run(
        &(),
        || stop.load(Ordering::Relaxed),
        #[cfg(feature = "horizon-chunk-probe")]
        Some(save),
        #[cfg(feature = "horizon-mesh-probe")]
        preview,
        #[cfg(feature = "horizon-mesh-probe")]
        false,
    )
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Use the Android native activity or Linux executable.");
}
