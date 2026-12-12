//! Exercise the real transport without a window or graphics driver.
//! The caller supplies an isolated existing creative save and its own resources.
use horizon_game::{SoloHit, SoloPaths, SoloPlay, prepare_embedded_solo};
use std::{
    env,
    error::Error,
    path::Path,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn wait_for(play: &mut SoloPlay, mut observed: impl FnMut(&SoloPlay) -> bool) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        play.poll()?;
        if observed(play) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for authoritative solo state".into());
        }
        thread::park_timeout(Duration::from_millis(10));
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [resources, private, world, player, x, y, z, before, placed] = args.as_slice() else {
        return Err("usage: embedded_solo_smoke RESOURCES PRIVATE_ROOT WORLD PLAYER X Y Z BEFORE_STATE PLACED_STATE".into());
    };
    let cell = [x.parse::<i32>()?, y.parse::<i32>()?, z.parse::<i32>()?];
    let below = [
        cell[0],
        cell[1].checked_sub(1).ok_or("support underflow")?,
        cell[2],
    ];
    let before = before.parse::<i32>()?;
    let placed = placed.parse::<i32>()?;
    if before == placed {
        return Err("expected two distinct registry states".into());
    }
    let engine = prepare_embedded_solo(SoloPaths::existing(
        Path::new(resources),
        Path::new(private),
        world,
    )?)?;
    let state = |play: &SoloPlay| play.view().and_then(|view| view.block(cell));

    let mut play = engine.open_play(player)?;
    wait_for(&mut play, |p| p.playable() && state(p).is_some())?;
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
    wait_for(&mut play, |p| state(p) == Some(placed))?;
    play.stop()?;

    let mut reopened = engine.open_play(player)?;
    wait_for(&mut reopened, |p| p.playable() && state(p).is_some())?;
    if state(&reopened) != Some(placed) {
        return Err("authoritative edit did not survive reloading the save".into());
    }
    reopened.stop()?;
    println!("embedded solo: placed state {placed} at {cell:?}; persisted across stop and reopen");
    Ok(())
}
