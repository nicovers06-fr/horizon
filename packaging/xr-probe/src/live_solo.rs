//! Bounded front-end for the real local server. A frontend never edits the
//! copy directly or falls back to the generated arena after an error.
use crate::world::{BLOCK, X, Y, Z};
#[path = "live_solo_coords.rs"]
mod coords;
include!(concat!(env!("OUT_DIR"), "/solo-relief/textures.rs"));
use anyhow::{Context, Result};
use coords::{absolute_block, hit_point, local_index};
use glam::Vec3;
use horizon_game::{RenderAssets, SoloHit, SoloPaths, SoloPlay, SoloPose, prepare_embedded_solo};
use horizon_world::registry::{BlockRegistry, BlockStateId};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) struct LiveScene {
    play: SoloPlay,
    registry: &'static BlockRegistry,
    base: Option<[i32; 3]>,
    tiles: Vec<Option<BlockStateId>>,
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
    pub(crate) fn new(paths: SoloPaths) -> Result<Self> {
        let engine = prepare_embedded_solo(paths).map_err(engine_error)?;
        let registry = engine.block_registry();
        let render = Arc::new(
            engine
                .load_block_render_assets_with_textures(TEXTURES)
                .map_err(engine_error)?,
        );
        let play = engine.open_play("HorizonXR").map_err(engine_error)?;
        Ok(Self {
            play,
            registry,
            render,
            base: None,
            tiles: vec![None; X.clone().count() * Y.clone().count() * Z.clone().count()],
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
        for y in Y {
            for z in Z {
                for x in X {
                    let p = [x, y, z];
                    let material = view
                        .block(absolute_block(base, p))
                        .map(|wire| canonical_state(self.registry, wire))
                        .transpose()?
                        .flatten();
                    let cell = &mut self.tiles[local_index(p).expect("bounded solo window")];
                    if *cell != material {
                        *cell = material;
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
        self.tiles.get(local_index(cell)?).copied().flatten()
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

    pub(crate) fn mesh(&self) -> Result<Vec<u8>> {
        let Some(base) = self.base else {
            return Ok(Vec::new());
        };
        crate::canonical_mesh::mesh(&self.render, base, |p| self.state(p))
    }

    pub(crate) fn take_spawn(&mut self) -> Option<Vec3> {
        self.spawn.take()
    }

    pub(crate) fn move_player(&mut self, head: Vec3, forward: Vec3) -> Result<()> {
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
        let relative = (head / BLOCK).to_array();
        self.play
            .tick_pose(
                SoloPose {
                    feet: std::array::from_fn(|i| f64::from(base[i]) + f64::from(relative[i])),
                    yaw: (-forward.x).atan2(forward.z).to_degrees(),
                    pitch: -forward.y.clamp(-1., 1.).asin().to_degrees(),
                },
                true,
                false,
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

fn canonical_state(registry: &BlockRegistry, wire: i32) -> Result<Option<BlockStateId>> {
    let id = BlockStateId(u32::try_from(wire)?);
    let state = registry.state(id).context("unknown solo block state")?;
    let air = matches!(
        state.name.as_str(),
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    );
    Ok((!air).then_some(id))
}
