//! Developer-only entrance to the first-run download worker.
use horizon_prepare::official_https;
use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [pins, fingerprint, cache] = args.as_slice() else {
        return Err(
            "usage: official_input_download RESEARCH_LOCK MANIFEST_SHA1 EXISTING_PRIVATE_CACHE"
                .into(),
        );
    };
    let progress = official_https::acquire(
        &fs::read(pins)?,
        fingerprint.to_str().ok_or("fingerprint must be ASCII")?,
        Path::new(cache),
        || false,
        |status| {
            if status.verified_files % 100 == 0 || status.verified_files == status.total_files {
                eprintln!(
                    "verified {}/{} files ({}/{} bytes)",
                    status.verified_files,
                    status.total_files,
                    status.verified_bytes,
                    status.total_bytes
                );
            }
        },
    )?;
    println!(
        "Verified {} input files ({} bytes); preparation still required.",
        progress.verified_files, progress.verified_bytes
    );
    Ok(())
}
