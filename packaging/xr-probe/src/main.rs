#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    horizon_xr_probe::run(&(), || stop.load(Ordering::Relaxed))
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Use the Android native activity or Linux executable.");
}
