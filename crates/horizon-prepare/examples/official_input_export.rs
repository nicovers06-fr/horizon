//! Developer-only entrance to the real, isolated export pipeline.
//! Run in a disposable copy of the release, never an existing user install.
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use horizon_prepare::{
        artifacts, prepare_with_runtime, runtime_process::ProcessExportRuntime, Options,
    };
    use std::{
        env, fs,
        path::{Path, PathBuf},
        time::Duration,
    };

    let args: Vec<_> = env::args_os().skip(1).collect();
    let [release, cache, jdk, home] = args.as_slice() else {
        return Err("usage: official_input_export DISPOSABLE_RELEASE VERIFIED_CACHE JAVA_BIN_DIR PRIVATE_JAVA_IMAGE_HOME".into());
    };
    let release = Path::new(release).canonicalize()?;
    let home = Path::new(home).canonicalize()?;
    if !home.starts_with(&release) {
        return Err(
            "the runtime image directory must belong to the private release workspace".into(),
        );
    }
    let cache = Path::new(cache).canonicalize()?;
    let server = cache.join("server.jar");
    if !server.is_file() || !cache.join("minecraft").is_dir() {
        return Err("first finish verified official input acquisition".into());
    }
    // A caller prepares a private image home independently. Desktop developers
    // use a private copy of a JDK (not symlinks to writable executable files).
    let stage = release.join(".local");
    fs::create_dir_all(&stage)?;
    let launcher = ProcessExportRuntime::new(
        Path::new(jdk),
        "java",
        &home,
        &release,
        Duration::from_secs(300),
        &|| false,
    )?;
    let opt = Options {
        root: release,
        import: true,
        minecraft_dir: Some(cache.join("minecraft")),
        server_jar: Some(server),
        java_home: None,
        inputs: artifacts::Inputs::default(),
        output: Some(PathBuf::from(&stage).join("isolated-prepared")),
    };
    let result = prepare_with_runtime(&opt, &|s| eprintln!("{s}"), &|_| {}, &launcher)?;
    println!("{}", result.display());
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This developer harness runs on a Linux host.");
    std::process::exit(2);
}
