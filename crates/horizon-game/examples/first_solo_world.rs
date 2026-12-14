//! Exercise first launch with real prepared resources but no imported save.
use horizon_game::{SoloPaths, prepare_embedded_solo};
use std::path::Path;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run_once(resources: &Path, private: &Path, reopening: bool) -> Result<()> {
    horizon_client::logging::init(private, "First-world smoke");
    let paths = if reopening {
        SoloPaths::existing(resources, private, "fixture")?
    } else {
        SoloPaths::first_world(resources, private, "fixture")?
    };
    let engine = prepare_embedded_solo(paths)?;
    let mut game = engine.open_play("HorizonXR")?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let pose = loop {
        game.poll()?;
        if game.playable() {
            break game.pose().ok_or("missing generated spawn")?.feet;
        }
        if Instant::now() > deadline {
            return Err("first solo world did not become playable".into());
        }
        std::thread::park_timeout(Duration::from_millis(10));
    };
    game.stop()?;
    println!("HORIZON_FIRST_WORLD_SPAWN {pose:?}");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [resources, private, phase] = args.as_slice() {
        let reopening = match phase.to_str() {
            Some("--create-child") => false,
            Some("--reopen-child") => true,
            _ => return Err("unknown first-world test phase".into()),
        };
        return run_once(Path::new(resources), Path::new(private), reopening);
    }
    let [resources, private] = args.as_slice() else {
        return Err("usage: first_solo_world PREPARED_RESOURCES EMPTY_PRIVATE_ROOT".into());
    };
    if Path::new(private).read_dir()?.next().is_some() {
        return Err("first-world smoke test requires an empty private root".into());
    }
    let executable = std::env::current_exe()?;
    let run = |phase| -> Result<String> {
        let output = std::process::Command::new(&executable)
            .args([resources, private])
            .arg(phase)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "{phase}: {}\n{}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        std::str::from_utf8(&output.stdout)?
            .lines()
            .find_map(|line| line.strip_prefix("HORIZON_FIRST_WORLD_SPAWN "))
            .map(str::to_owned)
            .ok_or_else(|| "first-world worker did not report its spawn".into())
    };
    // Engine registration is once per process. Reopening in a new process
    // tests disk state, not the first engine's cache.
    let spawn = run("--create-child")?;
    if run("--reopen-child")? != spawn {
        return Err("generated spawn did not persist across process restart".into());
    }
    println!("Generated and reopened the same private solo world at {spawn}");
    Ok(())
}
