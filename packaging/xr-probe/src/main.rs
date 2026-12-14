#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[cfg(feature = "horizon-solo-wire")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--check-solo-wire")
    {
        horizon_xr_probe::check_solo_wire()?;
        println!("Horizon XR local Play input OK");
        return Ok(());
    }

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

    #[cfg(feature = "horizon-mesh-probe")]
    {
        use anyhow::{Context, ensure};
        use std::path::Path;
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if args.first().is_some_and(|s| s == "--copy-preview-world") {
            ensure!(
                args.len() == 3,
                "usage: --copy-preview-world INPUT.zip NEW_DIRECTORY"
            );
            horizon_xr_probe::create_anvil_copy(Path::new(&args[1]), Path::new(&args[2]))?;
            println!("Horizon XR editable Anvil copy created");
            return Ok(());
        }
        if args
            .first()
            .is_some_and(|s| s == "--play-copy-fixture-step")
        {
            ensure!(
                args.len() == 3,
                "usage: --play-copy-fixture-step COPY stone|air"
            );
            let place = match args[2].to_str() {
                Some("stone") => true,
                Some("air") => false,
                _ => anyhow::bail!("expected stone or air"),
            };
            horizon_xr_probe::play_anvil_fixture_step(Path::new(&args[1]), place)?;
            return Ok(());
        }
        let edit = args.first().is_some_and(|s| s == "--edit-copy-block");
        let read = args.first().is_some_and(|s| s == "--read-copy-block");
        if edit || read {
            ensure!(
                args.len() == if edit { 6 } else { 5 },
                "usage: --edit-copy-block DIR X Y Z stone|air, or --read-copy-block DIR X Y Z"
            );
            let coord = |i: usize| -> anyhow::Result<i32> {
                Ok(args[i]
                    .to_str()
                    .context("coordinate must be UTF-8")?
                    .parse()?)
            };
            let local = [coord(2)?, coord(3)?, coord(4)?];
            let dir = Path::new(&args[1]);
            if read {
                match horizon_xr_probe::read_anvil_copy(dir, local)? {
                    None => println!("air"),
                    Some(3) => println!("stone"),
                    Some(value) => println!("material {value}"),
                }
            } else {
                let place = match args[5].to_str() {
                    Some("stone") => true,
                    Some("air") => false,
                    _ => anyhow::bail!("expected stone or air"),
                };
                horizon_xr_probe::edit_anvil_copy(dir, local, place)?;
                println!("Horizon XR Anvil block written to copy");
            }
            return Ok(());
        }
    }

    #[cfg(feature = "horizon-mesh-probe")]
    let preview = {
        let copy = std::env::var_os("HORIZON_XR_EDITABLE_COPY").map(std::path::PathBuf::from);
        #[cfg(feature = "horizon-live-solo")]
        let solo = std::env::var_os("HORIZON_XR_SOLO_ROOT")
            .map(std::path::PathBuf::from)
            .map(|root| {
                horizon_game::SoloPaths::first_world(&root.join("resources"), &root, "fixture")
            })
            .transpose()?;
        #[cfg(feature = "horizon-live-solo")]
        anyhow::ensure!(
            solo.is_none() || (copy.is_none() && preview.is_none()),
            "choose solo or a preview mode, not both"
        );
        anyhow::ensure!(
            copy.is_none() || preview.is_none(),
            "choose one preview mode"
        );
        let preview = copy
            .map(horizon_xr_probe::LaunchPreview::Editable)
            .or_else(|| preview.map(horizon_xr_probe::LaunchPreview::ReadOnly));
        #[cfg(feature = "horizon-live-solo")]
        let preview = solo.map(horizon_xr_probe::LaunchPreview::Solo).or(preview);
        preview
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
