//! Bounded front-end for the real local server. A frontend never edits the
//! copy directly or falls back to the generated arena after an error.
use crate::{
    solo_motion::Occupancy,
    world::{BLOCK, ORIGIN},
};
#[path = "live_solo_coords.rs"]
mod coords;
include!(concat!(env!("OUT_DIR"), "/solo-relief/textures.rs"));
use anyhow::{Context, Result};
use coords::{TILES, Window, absolute_block, hit_point};
use glam::{IVec3, Vec3};
use horizon_core::{
    geometry::{Aabb, Vec3 as WorldVec},
    position::BlockPos,
};
use horizon_game::{
    RenderAssets, SoloGeometry, SoloHit, SoloPaths, SoloPlay, SoloPose,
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
    geometry: SoloGeometry,
    spawn: Option<Vec3>,
    last_move: Option<Instant>,
    launched: Instant,
    correction: u64,
    mining: Option<Mining>,
    notices: Vec<&'static str>,
    noticed: Vec<&'static str>,
    pending_edit: Option<PendingEdit>,
}

struct Mining {
    block: [i32; 3],
    state: BlockStateId,
    face: [i32; 3],
    sequence: i32,
    last: Instant,
    work_ms: f64,
    finished: bool,
}

struct PendingEdit {
    cell: [i32; 3],
    state: i32,
    mining: bool,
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
        let geometry = engine.geometry();
        stage("Solo: bake block models and atlas");
        let render = Arc::new(engine.load_block_render_assets().map_err(engine_error)?);
        stage("Solo: start local server");
        let play = engine.open_play("HorizonXR").map_err(engine_error)?;
        stage("Solo: scene initialized");
        Ok(Self {
            play,
            registry,
            render,
            geometry,
            base: None,
            tiles: vec![None; TILES],
            loaded: vec![false; TILES],
            window: Window::default(),
            last_sample: None,
            spawn: None,
            last_move: None,
            launched: Instant::now(),
            correction: 0,
            mining: None,
            notices: Vec::new(),
            noticed: Vec::new(),
            pending_edit: None,
        })
    }

    pub(crate) fn notice(&mut self, label: &'static str) {
        if !self.noticed.contains(&label) {
            self.noticed.push(label);
            self.notices.push(label);
        }
    }

    pub(crate) fn drain_notices(&mut self, trace: &mut impl FnMut(&'static str)) {
        self.notices.drain(..).for_each(trace);
    }

    pub(crate) fn poll(&mut self) -> Result<bool> {
        self.play.poll().map_err(engine_error)?;
        if let Some(edit) = &self.pending_edit
            && let Some(state) = self.play.view().and_then(|v| v.block(edit.cell))
            && state != edit.state
        {
            let label = if edit.mining {
                "Solo: mining block update received"
            } else {
                "Solo: placement block update received"
            };
            self.pending_edit = None;
            self.notice(label);
        }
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
            self.mining = None;
            self.pending_edit = None;
            return Ok(had_world);
        };
        let mut dirty = false;
        let corrected = self.base.is_some() && self.correction != self.play.correction();
        let realigned = self.base.is_none() || corrected;
        if realigned {
            self.correction = self.play.correction();
            self.last_move = None;
            // The held target is compared with the corrected world's ray
            // in mine(), which aborts an old target before starting another.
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
        let window = if realigned {
            Window::for_position(center)
        } else {
            self.window.track(center)
        };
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
        if corrected {
            self.notice("Solo: server corrected player position");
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

    pub(crate) fn occupancy(&self, lo: Vec3, hi: Vec3) -> Occupancy {
        let Some(base) = self.base else {
            return Occupancy::Unknown;
        };
        let bounds = Aabb::new(world_vec(lo / BLOCK), world_vec(hi / BLOCK));
        let min = (lo / BLOCK).floor().as_ivec3();
        let max = (hi / BLOCK).floor().as_ivec3();
        let mut unknown = false;
        // Fences/walls may extend above their own voxel. An unloaded halo
        // does not prevent movement in the loaded cells themselves.
        for x in min.x..=max.x {
            for y in min.y.saturating_sub(1)..=max.y {
                for z in min.z..=max.z {
                    let p = [x, y, z];
                    let Some(i) = self.window.index(p).filter(|&i| self.loaded[i]) else {
                        unknown |= y >= min.y;
                        continue;
                    };
                    let Some(id) = self.tiles[i] else { continue };
                    let at = WorldVec::new(f64::from(x), f64::from(y), f64::from(z));
                    let hit = match self.geometry.collision(id) {
                        Some(boxes) => intersects(bounds, at, boxes),
                        None => intersects(
                            bounds,
                            at,
                            &self.geometry.outline(id, absolute_block(base, p)),
                        ),
                    };
                    if hit {
                        return Occupancy::Solid;
                    }
                }
            }
        }
        if unknown {
            Occupancy::Unknown
        } else {
            Occupancy::Free
        }
    }

    pub(crate) fn cast(&self, origin: Vec3, dir: Vec3) -> Option<(crate::world::Hit, Vec3)> {
        let base = self.base?;
        let start = (origin - ORIGIN) / BLOCK;
        let dir = dir.try_normalize()?;
        trace_cells(start, dir, |cell, start, end| {
            let id = self.state(cell)?;
            let boxes = self.geometry.outline(id, absolute_block(base, cell));
            clip_cell(&boxes, cell, world_vec(start), world_vec(end))
        })
    }

    pub(crate) fn highlight(&self, cell: [i32; 3]) -> Option<crate::vulkan::Cube> {
        let base = self.base?;
        let boxes = self
            .geometry
            .outline(self.state(cell)?, absolute_block(base, cell));
        let min = boxes
            .iter()
            .map(|b| view_vec(b.min_position()))
            .reduce(Vec3::min)?;
        let max = boxes
            .iter()
            .map(|b| view_vec(b.max_position()))
            .reduce(Vec3::max)?;
        Some(crate::vulkan::Cube {
            model: glam::Mat4::from_scale_rotation_translation(
                (max - min) * BLOCK + Vec3::splat(0.01),
                glam::Quat::IDENTITY,
                ORIGIN + (Vec3::from_array(cell.map(|c| c as f32)) + (min + max) * 0.5) * BLOCK,
            ),
            color: [1., 0.91, 0.48, 1.],
        })
    }

    pub(crate) fn mesh(&self) -> Result<crate::canonical_mesh::Mesh> {
        let Some(base) = self.base else {
            return Ok(crate::canonical_mesh::Mesh::default());
        };
        crate::canonical_mesh::mesh(
            &self.render,
            base,
            self.window.ranges(),
            |p| self.state(p),
            |id, index, at| {
                let biome = self
                    .play
                    .view()
                    .and_then(|v| v.biome(at))
                    .and_then(|id| self.play.biome_name(id));
                self.geometry.tint(id, index, biome, at)
            },
        )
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

    pub(crate) fn mine(&mut self, target: Option<crate::world::Hit>, grounded: bool) -> Result<()> {
        let Some(base) = self.base.filter(|_| self.play.playable()) else {
            self.mining = None;
            return Ok(());
        };
        let next = target.and_then(|hit| {
            let state = self.state(hit.cell)?;
            let face = hit.placement_face()?.direction().map(|n| n as i32);
            Some((absolute_block(base, hit.cell), state, face))
        });
        let now = Instant::now();
        if let Some(old) = &mut self.mining
            && next.is_some_and(|(block, state, _)| block == old.block && state == old.state)
        {
            let elapsed = now.duration_since(std::mem::replace(&mut old.last, now));
            if !old.finished
                && self
                    .play
                    .acknowledged_sequence()
                    .is_some_and(|ack| ack >= old.sequence)
                && let Some(ticks) = self.geometry.hand_mining_ticks(old.state)
            {
                // Start measuring after the server has processed START. Count
                // grounded and airborne time separately instead of changing the
                // whole hold deadline on a single airborne frame.
                old.work_ms += elapsed.min(Duration::from_millis(100)).as_secs_f64()
                    * if grounded { 1000. } else { 200. };
                if old.work_ms >= f64::from(ticks.max(1)) * 50. {
                    self.play
                        .finish_destroy_main_hand(old.block, old.face)
                        .map_err(engine_error)?;
                    old.finished = true;
                    self.notice("Solo: mining finish sent");
                }
            }
            return Ok(());
        }
        if let Some(old) = self.mining.take().filter(|old| !old.finished)
            && self.play.view().and_then(|view| view.block(old.block)) == Some(old.state.0 as i32)
        {
            self.play
                .abort_destroy_main_hand(old.block, old.face)
                .map_err(engine_error)?;
        }
        if let Some((block, state, face)) = next {
            let sequence = self
                .play
                .start_destroy_main_hand(block, face)
                .map_err(engine_error)?;
            self.mining = Some(Mining {
                block,
                state,
                face,
                sequence,
                last: now,
                work_ms: 0.,
                finished: false,
            });
            self.pending_edit = Some(PendingEdit {
                cell: block,
                state: state.0 as i32,
                mining: true,
            });
            self.notice("Solo: mining start sent");
        }
        Ok(())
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
            if !self
                .play
                .equip_block_if_empty(|name| self.registry.default_state(name).is_some())
            {
                self.notice("Solo: placement has no block in the hotbar");
                return Ok(());
            }
            self.play
                .use_main_hand(SoloHit {
                    block,
                    face,
                    point: hit_point(base, point),
                })
                .map_err(engine_error)?;
            let cell = std::array::from_fn(|i| block[i] + face[i]);
            self.pending_edit = self
                .play
                .view()
                .and_then(|view| view.block(cell))
                .map(|state| PendingEdit {
                    cell,
                    state,
                    mining: false,
                });
            self.notice("Solo: placement sent");
        } else {
            self.play
                .start_destroy_main_hand(block, face)
                .map_err(engine_error)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires prepared resources and the generated Survival fixture"]
fn survival_ray_places_owned_block_then_mines_it() -> Result<()> {
    use std::{path::PathBuf, thread};
    let resources = PathBuf::from(std::env::var("XR_E2E_RESOURCES")?);
    let private = PathBuf::from(std::env::var("XR_E2E_PRIVATE")?);
    let paths = SoloPaths::existing(&resources, &private, "fixture")?;
    let mut scene = LiveScene::new(paths, |stage| eprintln!("{stage}"))?;
    let deadline = Instant::now() + Duration::from_secs(90);
    let support = [0, -61, -2];
    let placed = [0, -60, -2];
    let air = scene
        .registry
        .default_state("minecraft:air")
        .context("fixture air state")?
        .0 as i32;
    let grass_block = scene
        .registry
        .default_state("minecraft:grass_block")
        .context("fixture grass block state")?
        .0 as i32;
    let dirt = scene
        .registry
        .default_state("minecraft:dirt")
        .context("fixture dirt state")?
        .0 as i32;
    while !scene.play.playable() || scene.play.view().and_then(|v| v.block(support)).is_none() {
        scene.poll()?;
        anyhow::ensure!(Instant::now() < deadline, "fixture spawn not ready");
        thread::park_timeout(Duration::from_millis(10));
    }
    let base = scene.base.context("fixture mesh base")?;
    let local = |p: [f32; 3]| {
        ORIGIN + Vec3::from_array(std::array::from_fn(|i| (p[i] - base[i] as f32) * BLOCK))
    };
    let eye = local([0.5, -58.38, -1.5]);
    // The test ray points down beside the player, as an offset tracked controller can.
    let pose = scene.play.pose().context("fixture pose")?;
    anyhow::ensure!(
        pose.feet[2] < -2.3,
        "fixture player must be beside placement"
    );
    scene
        .play
        .tick_pose(pose, true, false)
        .map_err(engine_error)?;
    use horizon_assets::terrain_vertex::{OPAQUE_LAYER, TerrainVertex};
    let grass = scene
        .render
        .sprite_layers
        .get("minecraft:block/grass_block_top")
        .or_else(|| scene.render.sprite_layers.get("block/grass_block_top"))
        .context("grass texture must be in the actual Relief atlas")?;
    let mesh = scene.mesh()?;
    anyhow::ensure!(
        mesh.solid
            .chunks_exact(std::mem::size_of::<TerrainVertex>())
            .any(|bytes| {
                let v = bytemuck::pod_read_unaligned::<TerrainVertex>(bytes);
                let [red, green, blue, _] = v.color.to_le_bytes();
                u32::from(v.layer & !OPAQUE_LAYER) == *grass && green > red && green > blue
            }),
        "no tinted grass top in the actual Solo terrain mesh"
    );
    // Check an actual Survival client's jump and landing against the server,
    // alongside the existing tint and authoritative block edit assertions.
    let correction = scene.play.correction();
    let mut motion = crate::solo_motion::Motion::default();
    let start = Vec3::from_array(std::array::from_fn(|i| {
        ((pose.feet[i] - f64::from(base[i])) * f64::from(BLOCK)) as f32
    }));
    let mut feet = start;
    let mut apex = start.y;
    for frame in 0..56 {
        if frame % 2 == 0 {
            scene.poll()?;
            anyhow::ensure!(
                scene.play.correction() == correction,
                "Solo server corrected jump/landing at frame {frame}"
            );
        }
        feet += motion.advance(feet, Vec3::ZERO, 0.025, frame == 0, |lo, hi| {
            scene.occupancy(lo, hi)
        });
        apex = apex.max(feet.y);
        if frame % 2 == 1 {
            scene.move_player(feet, Vec3::Z, motion.grounded, motion.horizontal_collision)?;
            thread::park_timeout(Duration::from_millis(55));
        }
    }
    scene.poll()?;
    anyhow::ensure!(
        scene.play.correction() == correction
            && apex > start.y + BLOCK
            && motion.grounded
            && (feet.y - start.y).abs() < 0.003,
        "Solo jump was rewound or failed to land: {feet:?} from {start:?}, apex {apex}"
    );

    let (hit, point) = scene
        .cast(eye, Vec3::NEG_Y)
        .context("no hit on fixture floor")?;
    anyhow::ensure!(
        absolute_block(base, hit.cell) == support,
        "incorrect fixture ray destination"
    );
    scene.action(&hit, point, true)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let local_placed = std::array::from_fn(|i| placed[i] - base[i]);
    while scene.state(local_placed).map(|id| id.0 as i32) != Some(dirt) {
        scene.poll()?;
        anyhow::ensure!(
            Instant::now() < deadline,
            "no authoritative dirt placement: {:?}",
            scene.noticed
        );
        thread::park_timeout(Duration::from_millis(20));
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while scene.play.view().and_then(|v| v.block(placed)) == Some(dirt) {
        scene.poll()?;
        if scene.play.view().and_then(|v| v.block(placed)) != Some(dirt) {
            break;
        }
        let (hit, _) = scene
            .cast(eye, Vec3::NEG_Y)
            .context("no hit on placed dirt")?;
        anyhow::ensure!(
            absolute_block(base, hit.cell) == placed,
            "incorrect dirt ray destination"
        );
        scene.mine(Some(hit), true)?;
        anyhow::ensure!(
            Instant::now() < deadline,
            "no authoritative break: {:?}",
            scene.noticed
        );
        thread::park_timeout(Duration::from_millis(25));
    }
    let view = scene.play.view().context("lost Solo world after mining")?;
    anyhow::ensure!(
        view.block(placed) == Some(air) && view.block(support) == Some(grass_block),
        "mining must remove exactly the placed block, not the grass support"
    );
    scene.play.stop().map_err(engine_error)?;
    Ok(())
}

fn world_vec(v: Vec3) -> WorldVec {
    WorldVec::new(f64::from(v.x), f64::from(v.y), f64::from(v.z))
}

fn view_vec(v: WorldVec) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

fn intersects(bounds: Aabb, at: WorldVec, boxes: &[Aabb]) -> bool {
    boxes.iter().any(|b| bounds.intersects(b.move_by(at)))
}

fn clip_cell(
    boxes: &[Aabb],
    p: [i32; 3],
    start: WorldVec,
    end: WorldVec,
) -> Option<(Vec3, [i32; 3])> {
    let b = BlockPos::new(p[0], p[1], p[2]);
    let hit = horizon_core::geometry::VoxelShape::clip_boxes(boxes.iter().copied(), start, end, b)?;
    Some((view_vec(hit.location), hit.direction.normal()))
}

/// Step only through cells intersected by the ray; the actual hit still
/// needs to intersect that cell's canonical outline (not its grid cube).
fn trace_cells(
    start: Vec3,
    dir: Vec3,
    mut clip: impl FnMut([i32; 3], Vec3, Vec3) -> Option<(Vec3, [i32; 3])>,
) -> Option<(crate::world::Hit, Vec3)> {
    let end = start + dir * 5.;
    let mut p = start.floor().as_ivec3();
    let mut step = IVec3::ZERO;
    let mut next = Vec3::splat(f32::INFINITY);
    let mut stride = next;
    for i in 0..3 {
        if dir[i].abs() > 1e-6 {
            step[i] = if dir[i] > 0. { 1 } else { -1 };
            let edge = p[i] as f32 + if step[i] > 0 { 1. } else { 0. };
            next[i] = ((edge - start[i]) / dir[i]).max(0.);
            stride[i] = dir[i].abs().recip();
        }
    }
    let mut nearest = None;
    let mut distance = 5.;
    for _ in 0..24 {
        let cell = p.to_array();
        if let Some((point, face)) = clip(cell, start, end) {
            let d = point.distance(start);
            if d <= distance {
                distance = d;
                nearest = Some((
                    crate::world::Hit::from_face(cell, face),
                    ORIGIN + point * BLOCK,
                ));
            }
        }
        let i = if next.x <= next.y && next.x <= next.z {
            0
        } else if next.y <= next.z {
            1
        } else {
            2
        };
        if next[i] > distance {
            break;
        }
        p[i] += step[i];
        next[i] += stride[i];
    }
    nearest
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    #[test]
    fn exact_slab_bounds_leave_air_above_the_half_voxel() {
        let slab = Aabb::new(WorldVec::new(0., 0., 0.), WorldVec::new(1., 0.5, 1.));
        let at = WorldVec::new(0., 0., 0.);
        let above = Aabb::new(WorldVec::new(0.2, 0.51, 0.2), WorldVec::new(0.8, 2.1, 0.8));
        assert!(!intersects(above, at, &[slab]));
        let lower = Aabb::new(WorldVec::new(0.2, 0.49, 0.2), WorldVec::new(0.8, 2.1, 0.8));
        assert!(intersects(lower, at, &[slab]));
        assert!(!intersects(lower, at, &[]));
    }

    #[test]
    fn ray_passes_the_empty_half_of_a_slab_and_selects_the_next_solid_face() {
        let slab = Aabb::new(WorldVec::new(0., 0., 0.), WorldVec::new(1., 0.5, 1.));
        let cube = Aabb::new(WorldVec::new(0., 0., 0.), WorldVec::new(1., 1., 1.));
        let cast = |y| {
            trace_cells(Vec3::new(0.2, y, 0.5), Vec3::X, |p, from, to| match p[0] {
                1 => clip_cell(&[slab], p, world_vec(from), world_vec(to)),
                2 => clip_cell(&[cube], p, world_vec(from), world_vec(to)),
                _ => None,
            })
            .unwrap()
            .0
        };
        assert_eq!(cast(0.75).cell, [2, 0, 0]);
        assert_eq!(cast(0.25).cell, [1, 0, 0]);
        assert_eq!(
            cast(0.25).placement_face().unwrap().direction(),
            [-1., 0., 0.]
        );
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
