//! Developer entry point for the mobile acquisition plan. Reads metadata
//! and checks an optional existing private staging cache; never downloads.
use horizon_prepare::official_inputs::OfficialInputs;
use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [pins, manifest, index, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: official_input_plan RESEARCH_LOCK VERSION_JSON ASSET_INDEX [PRIVATE_CACHE]"
                .into(),
        );
    };
    if rest.len() > 1 {
        return Err("expected at most one private cache".into());
    }
    let inputs = OfficialInputs::new(&fs::read(pins)?, &fs::read(manifest)?, &fs::read(index)?)?;
    println!(
        "{} official inputs, {} bytes",
        inputs.files().len(),
        inputs.total_bytes()
    );
    if let Some(path) = rest.first() {
        let progress = inputs.inspect(Path::new(path))?;
        println!(
            "verified: {}/{} files, {}/{} bytes",
            progress.verified_files,
            progress.total_files,
            progress.verified_bytes,
            progress.total_bytes
        );
    }
    Ok(())
}
