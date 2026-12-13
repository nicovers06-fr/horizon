//! Exercise first launch with real prepared resources but no imported save.
use horizon_game::{SoloPaths, prepare_embedded_solo};
use std::path::Path;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [resources, private] = args.as_slice() else {
        return Err("usage: first_solo_world PREPARED_RESOURCES EMPTY_PRIVATE_ROOT".into());
    };
    let private = Path::new(private);
    if private.read_dir()?.next().is_some() {
        return Err("first-world smoke test requires an empty private root".into());
    }
    horizon_client::logging::init(private, "First-world smoke");
    let paths = SoloPaths::first_world(Path::new(resources), private, "fixture")?;
    let engine = prepare_embedded_solo(paths)?;
    let mut spawn = None;
    for _ in 0..2 {
        let mut game = engine.open_play("HorizonXR")?;
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            game.poll()?;
            if game.playable() {
                let pose = game.pose().ok_or("missing generated spawn")?.feet;
                if let Some(first) = spawn {
                    if pose != first {
                        return Err("generated spawn did not persist".into());
                    }
                } else {
                    spawn = Some(pose);
                }
                break;
            }
            if Instant::now() > deadline {
                return Err("first solo world did not become playable".into());
            }
            std::thread::park_timeout(Duration::from_millis(10));
        }
        game.stop()?;
        SoloPaths::existing(Path::new(resources), private, "fixture")?;
    }
    println!("Generated and reopened the same private solo world at {spawn:?}");
    Ok(())
}
