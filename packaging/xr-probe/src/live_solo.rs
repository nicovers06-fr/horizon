//! Bounded front-end for the real local server. A frontend never edits the
//! copy directly or falls back to the generated arena after an error.
use crate::world::BLOCK;
#[path = "live_solo_coords.rs"]
mod coords;
include!(concat!(env!("OUT_DIR"), "/solo-relief/textures.rs"));
use anyhow::{Context, Result};
use coords::{TILES, Window, absolute_block, hit_point};
use glam::Vec3;
use horizon_game::{
    RenderAssets, SoloHit, SoloPaths, SoloPlay, SoloPose,
    prepare_embedded_solo_with_default_art_traced,
};
use horizon_world::registry::{BlockRegistry, BlockStateId};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct LiveScene {
    play: SoloPlay,
    registry: &'static BlockRegistry,
    base: Option<[i32; 3]>,
    tiles: Vec<Option<BlockStateId>>,
    loaded: Vec<bool>,
    window: Window,
    last_sample: Option<Instant>,
    render: Arc<RenderAssets>,
    spawn: Option<Vec3>,
    last_move: Option<Instant>,
    launched: Instant,
    correction: u64,
}

fn engine_error(e: Box<dyn std::error::Error>) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

impl LiveScene {
    pub(crate) fn new(paths: SoloPaths, mut stage: impl FnMut(&'static str)) -> Result<Self> {
        stage("Solo: initialize game data");
        let engine = prepare_embedded_solo_with_default_art_traced(paths, TEXTURES, &mut stage)
            .map_err(engine_error)?;
        let registry = engine.block_registry();
        stage("Solo: bake block models and atlas");
        let render = Arc::new(engine.load_block_render_assets().map_err(engine_error)?);
        stage("Solo: start local server");
        let play = engine.open_play("HorizonXR").map_err(engine_error)?;
        stage("Solo: scene initialized");
        Ok(Self {
            play,
            registry,
            render,
            base: None,
            tiles: vec![None; TILES],
            loaded: vec![false; TILES],
            window: Window::default(),
            last_sample: None,
            spawn: None,
            last_move: None,
            launched: Instant::now(),
            correction: 0,
        })
    }

    pub(crate) fn poll(&mut self) -> Result<bool> {
        self.play.poll().map_err(engine_error)?;
        let Some(view) = self.play.view().filter(|_| self.play.playable()) else {
            if self.correction == 0 && self.launched.elapsed() >= Duration::from_secs(90) {
                anyhow::bail!("timed out waiting for the real solo world");
            }
            // Clear stale terrain during dimension transitions or reconfiguration.
            let had_world = self.base.take().is_some();
            self.tiles.fill(None);
            self.loaded.fill(false);
            self.last_sample = None;
            self.spawn = None;
            self.last_move = None;
            return Ok(had_world);
        };
        let mut dirty = false;
        if self.base.is_none() || self.correction != self.play.correction() {
            self.correction = self.play.correction();
            self.last_move = None;
            let pose = self.play.pose().context("missing live solo spawn")?;
            self.base = Some(pose.feet.map(|p| p.floor() as i32));
            self.spawn = Some(Vec3::from_array(
                pose.feet.map(|p| ((p - p.floor()) as f32) * BLOCK),
            ));
            dirty = true;
        }
        let base = self.base.expect("valid solo window");
        let pose = self.play.pose().context("missing live solo pose")?;
        let center = std::array::from_fn(|i| pose.feet[i].floor() as i32 - base[i]);
        let window = Window::for_position(center);
        dirty |= self.window != window;
        let now = Instant::now();
        if !dirty
            && self
                .last_sample
                .is_some_and(|then| now.duration_since(then) < Duration::from_millis(50))
        {
            return Ok(false);
        }
        self.window = window;
        self.last_sample = Some(now);
        let [xs, ys, zs] = window.ranges();
        for y in ys {
            for z in zs.clone() {
                for x in xs.clone() {
                    let p = [x, y, z];
                    let index = window.index(p).expect("bounded solo window");
                    let wire = view.block(absolute_block(base, p));
                    self.loaded[index] = wire.is_some();
                    let material = wire
                        .map(|wire| canonical_state(self.registry, wire))
                        .transpose()?
                        .flatten();
                    if self.tiles[index] != material {
                        self.tiles[index] = material;
                        dirty = true;
                    }
                }
            }
        }
        Ok(dirty)
    }

    pub(crate) fn render_assets(&self) -> &Arc<RenderAssets> {
        &self.render
    }

    fn state(&self, cell: [i32; 3]) -> Option<BlockStateId> {
        self.tiles[self.window.index(cell)?]
    }

    pub(crate) fn voxel(&self, cell: [i32; 3]) -> Option<u16> {
        let state = self.state(cell)?;
        // Compatibility with the bounded locomotion/selection probe only. No
        // preview material ID is sent to the real world's render path.
        crate::preview_registry::server_material(self.registry, state.0 as i32)
            .ok()
            .flatten()
            .or(Some(0))
    }

    pub(crate) fn solid_half(&self, half_cell: [i32; 3]) -> Option<bool> {
        if self.base.is_none() {
            return None;
        }
        let block = half_cell.map(|i| i.div_euclid(2));
        if !self.loaded[self.window.index(block)?] {
            return None;
        }
        Some(crate::preview_shapes::solid(half_cell, |p| self.voxel(p)))
    }

    pub(crate) fn mesh(&self) -> Result<Vec<u8>> {
        let Some(base) = self.base else {
            return Ok(Vec::new());
        };
        crate::canonical_mesh::mesh(&self.render, base, self.window.ranges(), |p| self.state(p))
    }

    pub(crate) fn take_spawn(&mut self) -> Option<Vec3> {
        self.spawn.take()
    }

    pub(crate) fn move_player(
        &mut self,
        feet: Vec3,
        forward: Vec3,
        grounded: bool,
        horizontal_collision: bool,
    ) -> Result<()> {
        let Some(base) = self.base.filter(|_| self.play.playable()) else {
            return Ok(());
        };
        let now = Instant::now();
        if self
            .last_move
            .is_some_and(|then| now.duration_since(then) < Duration::from_millis(50))
        {
            return Ok(());
        }
        self.last_move = Some(now);
        // Translation is in the preview's metres; the server protocol uses block units.
        let relative = (feet / BLOCK).to_array();
        self.play
            .tick_pose(
                SoloPose {
                    feet: std::array::from_fn(|i| f64::from(base[i]) + f64::from(relative[i])),
                    yaw: (-forward.x).atan2(forward.z).to_degrees(),
                    pitch: -forward.y.clamp(-1., 1.).asin().to_degrees(),
                },
                grounded,
                horizontal_collision,
            )
            .map_err(engine_error)
    }

    pub(crate) fn action(
        &mut self,
        hit: &crate::world::Hit,
        point: Vec3,
        place: bool,
    ) -> Result<()> {
        let Some(base) = self.base.filter(|_| self.play.playable()) else {
            return Ok(());
        };
        let Some(face) = hit.placement_face() else {
            return Ok(());
        };
        let block = absolute_block(base, hit.cell);
        let face = face.direction().map(|n| n as i32);
        if place {
            self.play.use_main_hand(SoloHit {
                block,
                face,
                point: hit_point(base, point),
            })
        } else {
            self.play.start_destroy_main_hand(block, face)
        }
        .map_err(engine_error)?;
        Ok(())
    }
}

/// NativeActivity starts on a default Rust thread, too small for the desktop
/// engine's startup policy. Keep Android/Vulkan handles on the calling thread.
#[cfg(target_os = "android")]
pub(crate) fn load_on_worker(
    paths: SoloPaths,
    mut trace: impl FnMut(&'static str),
) -> Result<LiveScene> {
    on_engine_worker(move |stage| LiveScene::new(paths, stage), &mut trace)
}

#[cfg(any(target_os = "android", test))]
fn on_engine_worker<T: Send + 'static>(
    init: impl FnOnce(&mut dyn FnMut(&'static str)) -> Result<T> + Send + 'static,
    trace: &mut dyn FnMut(&'static str),
) -> Result<T> {
    trace("Solo: start engine worker");
    let (progress_tx, progress_rx) = std::sync::mpsc::sync_channel(0);
    let (recorded_tx, recorded_rx) = std::sync::mpsc::sync_channel(0);
    let worker = horizon_game::spawn_solo_worker("Horizon Solo bootstrap".into(), move || {
        init(&mut |stage| {
            // The on-device marker must be on disk before entering a stage
            // that could terminate the whole process.
            if progress_tx.send(stage).is_ok() {
                let _ = recorded_rx.recv();
            }
        })
    })
    .context("start guest-sized Solo thread")?;
    for stage in progress_rx {
        trace(stage);
        let _ = recorded_tx.send(());
    }
    match worker.join() {
        Ok(Ok(scene)) => Ok(scene),
        Ok(Err(error)) => Err(error),
        Err(_) => {
            trace("Solo: engine worker panicked");
            anyhow::bail!("Solo engine worker panicked")
        }
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn full_generated_relief_pack_passes_the_runtime_validator() {
        for category in ["block/", "item/"] {
            let prefix = format!("assets/minecraft/textures/{category}");
            assert!(TEXTURES.iter().any(|(path, _)| path.starts_with(&prefix)));
        }
        horizon_game::SoloEngine::validate_default_art(TEXTURES).unwrap();
    }

    #[test]
    fn relief_validation_still_rejects_bad_paths_and_entries() {
        use horizon_game::SoloEngine;
        let (path, png) = TEXTURES[0];
        for invalid in [
            "assets/minecraft/textures/item/../stone.png",
            "assets/minecraft/textures/entity/stone.png",
            "assets/minecraft/textures/item/.png",
            "assets/minecraft/textures/item/Stone.png",
        ] {
            assert!(SoloEngine::validate_default_art(&[(invalid, png)]).is_err());
        }
        assert!(SoloEngine::validate_default_art(&[(path, b"not a PNG")]).is_err());
        assert!(SoloEngine::validate_default_art(&[(path, png), (path, png)]).is_err());
    }

    #[test]
    fn engine_bootstrap_runs_off_the_frontend_thread_and_reports_progress() {
        let caller = std::thread::current().id();
        let mut steps = Vec::new();
        let value = on_engine_worker(
            move |stage| {
                assert_ne!(std::thread::current().id(), caller);
                stage("Solo: test initializing");
                Ok(42)
            },
            &mut |stage| steps.push(stage),
        )
        .unwrap();
        assert_eq!(value, 42);
        assert_eq!(
            steps,
            ["Solo: start engine worker", "Solo: test initializing"]
        );
    }

    #[test]
    fn engine_bootstrap_turns_a_worker_panic_into_a_reportable_failure() {
        let mut steps = Vec::new();
        assert!(
            on_engine_worker::<()>(|_| panic!("synthetic startup fault"), &mut |stage| steps
                .push(stage),)
            .is_err()
        );
        assert_eq!(steps.last(), Some(&"Solo: engine worker panicked"));
    }
}

fn canonical_state(registry: &BlockRegistry, wire: i32) -> Result<Option<BlockStateId>> {
    let id = BlockStateId(u32::try_from(wire)?);
    let state = registry.state(id).context("unknown solo block state")?;
    let air = matches!(
        state.name.as_str(),
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    );
    Ok((!air).then_some(id))
}
