//! Exercise the real transport without a window or graphics driver.
//! The caller supplies an isolated existing creative save and its own resources.
use horizon_game::{
    SoloHit, SoloPaths, SoloPlay, prepare_embedded_solo, prepare_embedded_solo_with_data_mods,
};
use std::{
    env,
    error::Error,
    path::Path,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn wait_for(
    play: &mut SoloPlay,
    phase: &str,
    mut observed: impl FnMut(&SoloPlay) -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        play.poll()?;
        if observed(play) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "timed out during {phase}; playable={}, pose={:?}, ack={:?}",
                play.playable(),
                play.pose().map(|p| p.feet),
                play.acknowledged_sequence()
            )
            .into());
        }
        thread::park_timeout(Duration::from_millis(10));
    }
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1).peekable();
    let mods = args.peek().is_some_and(|arg| arg == "--data-mods");
    if mods {
        args.next();
    }
    let args: Vec<_> = args.collect();
    let [resources, private, world, player, x, y, z, before, placed] = args.as_slice() else {
        return Err("usage: embedded_solo_smoke [--data-mods] RESOURCES PRIVATE_ROOT WORLD PLAYER X Y Z BEFORE_STATE PLACED_STATE (use a namespaced mod block in --data-mods mode)".into());
    };
    let cell = [x.parse::<i32>()?, y.parse::<i32>()?, z.parse::<i32>()?];
    let below = [
        cell[0],
        cell[1].checked_sub(1).ok_or("support underflow")?,
        cell[2],
    ];
    let before = before.parse::<i32>()?;
    let paths = SoloPaths::existing(Path::new(resources), Path::new(private), world)?;
    horizon_client::logging::init(&std::fs::canonicalize(private)?, "Embedded solo smoke");
    let engine = if mods {
        prepare_embedded_solo_with_data_mods(paths)?
    } else {
        prepare_embedded_solo(paths)?
    };
    // Check that the same composed sources can bake a desktop atlas without
    // opening a graphics surface. Does not verify actual headset rendering.
    let placed = if mods {
        let (namespace, _) = placed
            .split_once(':')
            .ok_or("missing mod block namespace")?;
        if namespace == "minecraft" {
            return Err("expected a fixture content mod's block, not a vanilla block".into());
        }
        let block = engine
            .block_registry()
            .default_state(placed)
            .ok_or("missing fixture mod block in the authoritative registry")?;
        let render = engine.load_block_render_assets()?;
        if render.model_catalog.render_bounds(block).is_none() {
            return Err("fixture mod block has no baked geometry".into());
        }
        let sprite = render
            .model_catalog
            .particle(block)
            .ok_or("missing fixture mod block sprite")?;
        if sprite >= render.texture_layers || render.sprite_size == 0 {
            return Err("fixture sprite is not in the canonical block atlas".into());
        }
        i32::try_from(block.0)?
    } else {
        placed.parse::<i32>()?
    };
    if before == placed {
        return Err("expected two distinct registry states".into());
    }
    let state = |play: &SoloPlay| play.view().and_then(|view| view.block(cell));

    let mut play = engine.open_play(player)?;
    wait_for(&mut play, "initial load", |p| {
        p.playable() && state(p).is_some()
    })?;
    if state(&play) != Some(before) {
        return Err("initial authoritative block does not match the fixture".into());
    }
    let pose = play.pose().ok_or("missing solo pose")?;
    play.tick_pose(pose, true, false)?;
    play.use_main_hand(SoloHit {
        block: below,
        face: [0, 1, 0],
        point: [
            f64::from(cell[0]) + 0.5,
            f64::from(cell[1]),
            f64::from(cell[2]) + 0.5,
        ],
    })?;
    wait_for(&mut play, "block placement", |p| state(p) == Some(placed))?;
    play.stop()?;

    let mut reopened = engine.open_play(player)?;
    wait_for(&mut reopened, "reopen", |p| {
        p.playable() && state(p).is_some()
    })?;
    if state(&reopened) != Some(placed) {
        return Err("authoritative edit did not survive reloading the save".into());
    }
    reopened.stop()?;
    println!("embedded solo: placed state {placed} at {cell:?}; persisted across stop and reopen");
    Ok(())
}
