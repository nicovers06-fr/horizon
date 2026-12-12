#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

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
    )
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Use the Android native activity or Linux executable.");
}
