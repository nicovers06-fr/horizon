//! Bounded standalone playtest of XR input and the Horizon terrain renderer.
//! Original arena; the chunk build persists it with Horizon's region codec.
#[cfg(not(feature = "horizon-chunk-probe"))]
use std::collections::BTreeMap;

use glam::{IVec3, Mat4, Quat, Vec2, Vec3};

pub(crate) const BLOCK: f32 = 0.62;
pub(crate) const ORIGIN: Vec3 = Vec3::new(0., -1.35, 0.);
const RADIUS: f32 = 0.19;
const SPEED: f32 = 1.35;
pub(crate) const X: std::ops::RangeInclusive<i32> = -6..=6;
pub(crate) const Z: std::ops::RangeInclusive<i32> = -13..=3;
pub(crate) const Y: std::ops::RangeInclusive<i32> = -1..=4;
#[cfg(feature = "horizon-mesh-probe")]
use crate::{
    build_palette::Block,
    demo_save::{Edits, MAX_EDITS, Store},
};
#[cfg(feature = "horizon-mesh-probe")]
use anyhow::Context;

#[cfg_attr(not(feature = "horizon-chunk-probe"), derive(Default))]
pub(crate) struct Arena {
    #[cfg(feature = "horizon-live-solo")]
    pub(crate) live: Option<crate::live_solo::LiveScene>,
    #[cfg(not(feature = "horizon-chunk-probe"))]
    changes: BTreeMap<[i32; 3], Option<u16>>,
    #[cfg(feature = "horizon-chunk-probe")]
    grid: crate::chunks::Grid,
    #[cfg(feature = "horizon-chunk-probe")]
    writer: Option<crate::chunks::Writer>,
    #[cfg(feature = "horizon-mesh-probe")]
    mesh_cache: std::cell::RefCell<crate::chunk_mesh::Cache>,
    #[cfg(feature = "horizon-mesh-probe")]
    preview: Option<crate::region_preview::Patch>,
    #[cfg(feature = "horizon-mesh-probe")]
    stream: Option<crate::preview_stream::Stream>,
    #[cfg(feature = "horizon-mesh-probe")]
    preview_height: std::ops::RangeInclusive<i32>,
    #[cfg(feature = "horizon-mesh-probe")]
    anvil: Option<crate::anvil_copy::CopyWorld>,
    // Successful writes override any stale snapshots held by the stream worker.
    #[cfg(feature = "horizon-mesh-probe")]
    anvil_edits: Edits,
    // Present only in the built-in procedural world. None is a broken
    // block when it is a value in the overlay, not a missing entry.
    #[cfg(feature = "horizon-mesh-probe")]
    stream_edits: Option<Edits>,
    #[cfg(feature = "horizon-mesh-probe")]
    demo_save: Option<Store>,
    #[cfg(feature = "horizon-mesh-probe")]
    demo_save_fault: bool,
    #[cfg(feature = "horizon-mesh-probe")]
    build_block: Block,
}

/// Keep the launch scene, including its writer and pending saves, resident.
#[cfg(feature = "horizon-mesh-probe")]
pub(crate) struct SampleSwitch {
    alternate: Arena,
    pub(crate) active: bool,
    armed: bool,
}

#[cfg(feature = "horizon-mesh-probe")]
impl SampleSwitch {
    pub(crate) fn new() -> anyhow::Result<Self> {
        let alternate = Arena {
            stream: Some(crate::preview_stream::Stream::new()?),
            stream_edits: Some(Edits::new()),
            ..Arena::default()
        };
        Ok(Self {
            alternate,
            active: false,
            armed: false,
        })
    }

    pub(crate) fn with_storage(path: Option<&std::path::Path>) -> anyhow::Result<Self> {
        let mut sample = Self::new()?;
        match path
            .context("generated demo save path unavailable")
            .and_then(Store::open)
        {
            Ok((store, edits)) => {
                sample.alternate.demo_save = Some(store);
                sample.alternate.stream_edits = Some(edits);
            }
            Err(error) => {
                crate::info(format_args!("Generated demo opened read-only: {error:#}"));
                sample.alternate.demo_save_fault = true;
            }
        }
        Ok(sample)
    }

    /// Require a release after focus is lost; one switch per B press.
    pub(crate) fn update(&mut self, button: Option<bool>, scene: &mut Arena) -> bool {
        match button {
            None => self.armed = false,
            Some(false) => self.armed = true,
            Some(true) if std::mem::take(&mut self.armed) => {
                std::mem::swap(scene, &mut self.alternate);
                self.active = !self.active;
                scene.reset_stream();
                return true;
            }
            Some(true) => {}
        }
        false
    }
}

#[cfg(feature = "horizon-chunk-probe")]
impl Default for Arena {
    fn default() -> Self {
        let mut grid = crate::chunks::Grid::new();
        for x in X {
            for y in Y {
                for z in Z {
                    if let Some(material) = Self::base([x, y, z]) {
                        grid.set([x, y, z], Some(material))
                            .expect("fixed arena palette and bounds");
                    }
                }
            }
        }
        Self {
            #[cfg(feature = "horizon-live-solo")]
            live: None,
            grid,
            writer: None,
            #[cfg(feature = "horizon-mesh-probe")]
            mesh_cache: Default::default(),
            #[cfg(feature = "horizon-mesh-probe")]
            preview: None,
            #[cfg(feature = "horizon-mesh-probe")]
            stream: None,
            #[cfg(feature = "horizon-mesh-probe")]
            preview_height: Y,
            #[cfg(feature = "horizon-mesh-probe")]
            anvil: None,
            #[cfg(feature = "horizon-mesh-probe")]
            anvil_edits: Edits::new(),
            #[cfg(feature = "horizon-mesh-probe")]
            stream_edits: None,
            #[cfg(feature = "horizon-mesh-probe")]
            demo_save: None,
            #[cfg(feature = "horizon-mesh-probe")]
            demo_save_fault: false,
            #[cfg(feature = "horizon-mesh-probe")]
            build_block: Block::default(),
        }
    }
}

impl Arena {
    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn demo_save_fault(&self) -> bool {
        self.demo_save_fault
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn is_preview(&self) -> bool {
        self.is_live() || self.preview.is_some() || self.stream.is_some()
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn is_live(&self) -> bool {
        #[cfg(feature = "horizon-live-solo")]
        return self.live.is_some();
        #[cfg(not(feature = "horizon-live-solo"))]
        false
    }

    /// The same loaded scene and action route are used by both render loops.
    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn edit_from_ray(
        &mut self,
        origin: Vec3,
        ray: Vec3,
        place: bool,
        head: Vec3,
    ) -> anyhow::Result<bool> {
        let Some((hit, point)) = self.trace_hit(origin, ray) else {
            #[cfg(feature = "horizon-live-solo")]
            if place && let Some(live) = &mut self.live {
                live.notice("Solo: place pressed with no reachable ray hit");
            }
            return Ok(false);
        };
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &mut self.live {
            live.action(&hit, point, place)?;
            return Ok(false);
        }
        let _ = point;
        #[cfg(all(target_os = "android", horizon_relief))]
        let sound = if place {
            self.placement(&hit).map(|(_, block)| block)
        } else {
            self.voxel(hit.cell)
        };
        let changed = self.edit(hit, place, head);
        #[cfg(all(target_os = "android", horizon_relief))]
        if changed && let Some(block) = sound {
            crate::android_relief::play(block, if place { 1 } else { 2 });
        }
        Ok(changed)
    }

    #[cfg(feature = "horizon-live-solo")]
    pub(crate) fn mine_live(
        &mut self,
        aim: Option<(Vec3, Vec3)>,
        grounded: bool,
    ) -> anyhow::Result<()> {
        let target = aim.and_then(|(origin, direction)| self.hit(origin, direction));
        if let Some(live) = &mut self.live {
            if aim.is_some() && target.is_none() {
                live.notice("Solo: break held with no reachable ray hit");
            }
            live.mine(target, grounded)?;
        }
        Ok(())
    }

    #[cfg(feature = "horizon-live-solo")]
    pub(crate) fn update_live(&mut self) -> anyhow::Result<(bool, Option<Vec3>)> {
        let Some(live) = &mut self.live else {
            return Ok((false, None));
        };
        let dirty = live.poll()?;
        if dirty {
            self.mesh_cache = Default::default();
        }
        Ok((dirty, live.take_spawn()))
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn reset_stream(&mut self) -> bool {
        let Some(stream) = self.stream.as_mut() else {
            return false;
        };
        let old_x = stream.x_range();
        let old_z = stream.z_range();
        stream.reset();
        let new_x = stream.x_range();
        let new_z = stream.z_range();
        if old_x == new_x && old_z == new_z {
            return false;
        }
        let cache = self.mesh_cache.get_mut();
        cache.shift_x_window(old_x, new_x);
        cache.shift_z_window(old_z, new_z);
        true
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn update_stream(&mut self, head: Vec3) -> bool {
        let local = ((head - ORIGIN) / BLOCK).floor().as_ivec3();
        let Some(stream) = self.stream.as_mut() else {
            return false;
        };
        let old_x = stream.x_range();
        let old_z = stream.z_range();
        if !stream.update(local.x, local.z) {
            return false;
        }
        let cache = self.mesh_cache.get_mut();
        cache.shift_x_window(old_x, stream.x_range());
        cache.shift_z_window(old_z, stream.z_range());
        true
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn load_preview(&mut self, path: &std::path::Path) -> anyhow::Result<bool> {
        let Some(source) = crate::region_preview::DiskPreview::open(path)? else {
            return Ok(false);
        };
        self.apply_preview(source)?;
        Ok(true)
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn load_anvil_copy(&mut self, path: &std::path::Path) -> anyhow::Result<()> {
        let copy = crate::anvil_copy::CopyWorld::open(path)?;
        self.apply_preview(copy.source())?;
        self.anvil = Some(copy);
        Ok(())
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn apply_preview(
        &mut self,
        source: crate::region_preview::DiskPreview,
    ) -> anyhow::Result<()> {
        let height = source.height.clone();
        if let Some(radius) = source.grid {
            self.stream = Some(crate::preview_stream::Stream::grid(source, radius)?);
            self.preview = None;
        } else if let Some(rows) = source.rows {
            self.stream = Some(crate::preview_stream::Stream::disk(source, rows)?);
            self.preview = None;
        } else {
            self.preview = Some(source.patch()?);
            self.stream = None;
        }
        self.preview_height = height;
        self.anvil = None;
        self.anvil_edits.clear();
        self.stream_edits = None;
        self.demo_save = None;
        self.demo_save_fault = false;
        self.mesh_cache = Default::default();
        Ok(())
    }

    #[cfg(feature = "horizon-chunk-probe")]
    pub(crate) fn load(&mut self, path: std::path::PathBuf) -> Result<(), (u8, anyhow::Error)> {
        // Acquire the writer's exclusive lock before reading any existing chunks.
        let writer = crate::chunks::Writer::start(path.clone()).map_err(|error| (2, error))?;
        self.grid.load(&path).map_err(|error| (3, error))?;
        #[cfg(feature = "horizon-mesh-probe")]
        {
            self.mesh_cache = Default::default();
        }
        self.writer = Some(writer);
        Ok(())
    }

    pub(crate) fn mesh(&self) -> Vec<u8> {
        #[cfg(not(feature = "horizon-mesh-probe"))]
        {
            crate::terrain::mesh_from(X, Y, Z, BLOCK, |p| self.voxel(p))
        }
        #[cfg(feature = "horizon-mesh-probe")]
        {
            self.mesh_cache.borrow_mut().mesh(
                self.stream
                    .as_ref()
                    .map_or(X, crate::preview_stream::Stream::x_range),
                self.preview_height.clone(),
                self.stream
                    .as_ref()
                    .map_or(Z, crate::preview_stream::Stream::z_range),
                BLOCK,
                |p| self.voxel(p),
            )
        }
    }

    pub(crate) fn voxel(&self, p @ [x, y, z]: [i32; 3]) -> Option<u16> {
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &self.live {
            return live.voxel(p);
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if self.stream.as_ref().is_none_or(|stream| stream.contains(p))
            && let Some(&after) = self.anvil_edits.get(&p)
        {
            return after;
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if let Some(stream) = &self.stream {
            if let Some(change) = self.stream_edits.as_ref().and_then(|edits| edits.get(&p))
                && stream.contains(p)
            {
                return *change;
            }
            return stream.get(p);
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if let Some(preview) = &self.preview {
            return preview.get(p);
        }
        if !Y.contains(&y) {
            return None;
        }
        if !X.contains(&x) || !Z.contains(&z) {
            return None;
        }
        #[cfg(not(feature = "horizon-chunk-probe"))]
        {
            if let Some(&v) = self.changes.get(&p) {
                return v;
            }
            Self::base(p)
        }
        #[cfg(feature = "horizon-chunk-probe")]
        {
            self.grid.get(p)
        }
    }

    fn base([x, y, z]: [i32; 3]) -> Option<u16> {
        // Keep the walkable floor intact; the pattern and pillars act as reference points.
        if y == -1 {
            return Some(if x == -1 || x == 0 {
                if z % 3 == 0 { 3 } else { 2 }
            } else {
                0
            });
        }
        let edge = x == *X.start() || x == *X.end() || z == *Z.start() || z == *Z.end();
        if edge && y < 2 {
            return Some(3);
        }
        if z == -7 && ((x == -3 && y < 4) || (x == 2 && y < 3)) {
            return Some(if x < 0 { 2 } else { 3 });
        }
        if (-5..=-4).contains(&z) && (-3..=-2).contains(&x) && y == 0 {
            return Some(2);
        }
        None
    }

    fn clear(&self, position: Vec3) -> bool {
        let local = position - ORIGIN;
        let lo = ((local - Vec3::new(RADIUS, local.y, RADIUS)) / BLOCK)
            .floor()
            .as_ivec3();
        let hi = ((local + Vec3::new(RADIUS, 0.45, RADIUS)) / BLOCK)
            .floor()
            .as_ivec3();
        if !X.contains(&lo.x) || !X.contains(&hi.x) || !Z.contains(&lo.z) || !Z.contains(&hi.z) {
            return false;
        }
        for x in lo.x..=hi.x {
            #[cfg(feature = "horizon-mesh-probe")]
            if self.is_preview() && (lo.z..=hi.z).any(|z| self.voxel([x, -1, z]).is_none()) {
                return false;
            }
            for y in 0..=hi.y.min(*Y.end()) {
                for z in lo.z..=hi.z {
                    if self.voxel([x, y, z]).is_some() {
                        return false;
                    }
                }
            }
        }
        true
    }

    #[cfg(feature = "horizon-mesh-probe")]
    fn preview_solid(&self, cell: [i32; 3]) -> bool {
        crate::preview_shapes::solid(cell, |p| self.voxel(p))
    }

    /// Probe locomotion only: grounded half-step up/down, with a bounded
    /// standing capsule approximation. The original arena keeps its controls.
    #[cfg(feature = "horizon-mesh-probe")]
    fn preview_step(&self, at: Vec3, feet: i32) -> Option<i32> {
        let local = at - ORIGIN;
        let half = BLOCK * 0.5;
        let lo = ((local - Vec3::splat(RADIUS)) / half).floor().as_ivec3();
        let hi = ((local + Vec3::splat(RADIUS)) / half).floor().as_ivec3();
        let footprint = || (lo.x..=hi.x).flat_map(|x| (lo.z..=hi.z).map(move |z| (x, z)));
        let extended = self.preview_height != Y;
        let (xs, zs) = self
            .stream
            .as_ref()
            .map_or((X, Z), |s| (s.x_range(), s.z_range()));
        // The legacy band has an unbroken reference floor. Extended maps
        // can instead have ground below that level and are bounded by tiles.
        if footprint().any(|(x, z)| {
            let (x, z) = (x.div_euclid(2), z.div_euclid(2));
            if extended {
                !xs.contains(&x) || !zs.contains(&z)
            } else {
                self.voxel([x, -1, z]).is_none()
            }
        }) {
            return None;
        }
        // Six half cells are 1.86 metres. Check the same occupied cells used
        // by the mesh, rather than treating a slab or stair as a cube.
        let floor = if extended {
            2 * *self.preview_height.start() + 1
        } else {
            0
        };
        ((feet - 1).max(floor)..=feet + 1).rev().find(|&y| {
            footprint().any(|(x, z)| self.preview_solid([x, y - 1, z]))
                && footprint()
                    .all(|(x, z)| (y..y + 6).all(|level| !self.preview_solid([x, level, z])))
        })
    }

    pub(crate) fn highlight(&self, cell: [i32; 3]) -> Option<crate::vulkan::Cube> {
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &self.live {
            return live.highlight(cell);
        }
        let _material = self.voxel(cell)?;
        let center = Self::center(cell);
        let full = Vec3::splat(BLOCK);
        #[cfg(feature = "horizon-mesh-probe")]
        let (center, full) = match _material {
            crate::preview_shapes::SLAB_BOTTOM | crate::preview_shapes::OAK_SLAB_BOTTOM => {
                (center - Vec3::Y * BLOCK * 0.25, full.with_y(BLOCK * 0.5))
            }
            crate::preview_shapes::SLAB_TOP | crate::preview_shapes::OAK_SLAB_TOP => {
                (center + Vec3::Y * BLOCK * 0.25, full.with_y(BLOCK * 0.5))
            }
            // Stairs keep the selection box of their owning voxel.
            _ => (center, full),
        };
        Some(crate::vulkan::Cube {
            model: Mat4::from_scale_rotation_translation(
                full + Vec3::splat(0.01),
                Quat::IDENTITY,
                center,
            ),
            color: [1., 0.91, 0.48, 1.],
        })
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn is_workbench(&self, hit: &Hit) -> bool {
        self.voxel(hit.cell) == Some(crate::preview_registry::CRAFTING_TABLE)
    }

    /// The log cue uses the same face as the edit, not a second projection.
    /// Keep a full outline over partial models where a full face could lie.
    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn selection(&self, hit: &Hit) -> Option<crate::vulkan::Cube> {
        if self.build_block != Block::OakLog
            || self
                .voxel(hit.cell)
                .is_some_and(crate::preview_shapes::is_partial)
            || (self.is_preview() && self.stream_edits.is_none())
        {
            return self.highlight(hit.cell);
        }
        let Some(face) = hit.placement_face() else {
            return self.highlight(hit.cell);
        };
        let direction = Vec3::from_array(face.direction());
        let center = Self::center(hit.cell) + direction * (BLOCK * 0.5 + 0.004);
        let mut size = Vec3::splat(BLOCK * 0.93);
        size[face.axis()] = 0.001;
        let color = if face.axis() == 1 {
            [1., 0.86, 0.32, 1.]
        } else {
            [0.26, 0.93, 1., 1.]
        };
        Some(crate::vulkan::Cube {
            model: Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, center),
            color,
        })
    }

    /// Grid ray cast with exact boundary stepping and a 5 m physical reach.
    pub(crate) fn hit(&self, origin: Vec3, ray: Vec3) -> Option<Hit> {
        self.trace_hit(origin, ray).map(|(hit, _)| hit)
    }

    pub(crate) fn trace_hit(&self, origin: Vec3, ray: Vec3) -> Option<(Hit, Vec3)> {
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &self.live {
            return live.cast(origin, ray);
        }
        let ray = ray.try_normalize()?;
        // The editable arena also contains partial blocks.
        let shaped = cfg!(feature = "horizon-mesh-probe");
        let scale = if shaped { BLOCK * 0.5 } else { BLOCK };
        let grid = (origin - ORIGIN) / scale;
        let mut cell = grid.floor().as_ivec3();
        let mut side = Vec3::splat(f32::INFINITY);
        let mut delta = side;
        let mut step = IVec3::ZERO;
        for i in 0..3 {
            if ray[i].abs() < 1e-6 {
                continue;
            }
            step[i] = if ray[i] > 0. { 1 } else { -1 };
            delta[i] = scale / ray[i].abs();
            let boundary = cell[i] as f32 + if step[i] > 0 { 1. } else { 0. };
            side[i] = (boundary - grid[i]) * scale / ray[i];
        }
        let mut prior = None;
        let mut distance = 0.0;
        #[cfg(feature = "horizon-mesh-probe")]
        let mut entered_face = None;
        for _ in 0..64 {
            let point = cell.to_array();
            #[cfg(feature = "horizon-mesh-probe")]
            if self.preview_solid(point) {
                let cell = point.map(|x| x.div_euclid(2));
                return Some((
                    Hit {
                        cell,
                        prior: entered_face.map(|(axis, inward): (usize, i32)| {
                            let mut adjacent = cell;
                            adjacent[axis] -= inward;
                            adjacent
                        }),
                    },
                    origin + ray * distance,
                ));
            }
            if !shaped && self.voxel(point).is_some() {
                return Some((Hit { cell: point, prior }, origin + ray * distance));
            }
            let axis = if side.x <= side.y && side.x <= side.z {
                0
            } else if side.y <= side.z {
                1
            } else {
                2
            };
            if side[axis] > 5. {
                break;
            }
            prior = Some(cell.to_array());
            #[cfg(feature = "horizon-mesh-probe")]
            {
                entered_face = Some((axis, step[axis]));
            }
            distance = side[axis];
            cell[axis] += step[axis];
            side[axis] += delta[axis];
        }
        None
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn select_build_block(&mut self, block: Block) {
        self.build_block = block;
    }

    /// Choose an in-cell merge only when the aim points at the exposed
    /// horizontal face of the matching slab. Other faces place normally.
    #[cfg(feature = "horizon-mesh-probe")]
    fn placement(&self, hit: &Hit) -> Option<([i32; 3], u16)> {
        use crate::preview_shapes::*;
        let adjacent = hit.prior?;
        let face = hit.placement_face();
        if let Some(PlacementFace { axis: 1, sign }) = face {
            let combined = match (self.build_block, self.voxel(hit.cell), sign) {
                (Block::OakSlab, Some(OAK_SLAB_BOTTOM), 1)
                | (Block::OakSlab, Some(OAK_SLAB_TOP), -1) => Some(OAK_SLAB_DOUBLE),
                (Block::StoneSlab, Some(SLAB_BOTTOM), 1)
                | (Block::StoneSlab, Some(SLAB_TOP), -1) => Some(STONE_SLAB_DOUBLE),
                _ => None,
            };
            if let Some(combined) = combined {
                return Some((hit.cell, combined));
            }
        }
        self.voxel(adjacent).is_none().then(|| {
            (
                adjacent,
                self.build_block.material(
                    face.map_or(1, PlacementFace::axis),
                    face.map_or(1, |face| face.sign),
                ),
            )
        })
    }

    pub(crate) fn edit(&mut self, hit: Hit, place: bool, head: Vec3) -> bool {
        #[cfg(feature = "horizon-live-solo")]
        if self.live.is_some() {
            return false; // never apply an offline write to the real world mode
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if self.anvil.is_some() {
            return self.edit_anvil(hit, place, head);
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if self.is_preview() {
            return self.edit_stream(hit, place, head);
        }
        if place {
            #[cfg(feature = "horizon-mesh-probe")]
            let Some((p @ [x, y, z], material)) = self.placement(&hit) else {
                return false;
            };
            #[cfg(not(feature = "horizon-mesh-probe"))]
            let Some(p @ [x, y, z]) = hit.prior.filter(|&p| self.voxel(p).is_none()) else {
                return false;
            };
            if !X.contains(&x) || !Z.contains(&z) || !(0..=4).contains(&y) {
                return false;
            }
            // Never place a block through the player. Apply and roll back
            // against the same collision predicate; only queue accepted edits.
            let previous = self.voxel(p);
            #[cfg(not(feature = "horizon-mesh-probe"))]
            let material = 3;
            self.set(p, Some(material));
            if !self.clear(head) {
                self.set(p, previous);
                return false;
            }
            self.persist(p);
        } else {
            if hit.cell[1] < 0 {
                return false;
            }
            self.set(hit.cell, None);
            self.persist(hit.cell);
        }
        true
    }

    #[cfg(feature = "horizon-mesh-probe")]
    fn edit_anvil(&mut self, hit: Hit, place: bool, head: Vec3) -> bool {
        let copy = self.anvil.as_ref().expect("opened Anvil copy");
        let (target, after) = if place {
            if self.build_block != Block::Stone {
                return false;
            }
            let Some(target) = hit.prior.filter(|&p| self.voxel(p).is_none()) else {
                return false;
            };
            (target, Some(Block::Stone.material(1, 1)))
        } else {
            if self.voxel(hit.cell) != Some(Block::Stone.material(1, 1)) {
                return false;
            }
            (hit.cell, None)
        };
        if self.stream.as_ref().is_some_and(|s| !s.contains(target))
            || (self.anvil_edits.len() >= MAX_EDITS && !self.anvil_edits.contains_key(&target))
            || Self::edit_obstructs_player(target, head, place)
        {
            return false;
        }
        if let Err(error) = copy.edit(target, place) {
            crate::info(format_args!("Anvil copy edit not saved: {error:#}"));
            return false;
        }
        self.anvil_edits.insert(target, after);
        self.mesh_cache.get_mut().dirty_block(target);
        true
    }

    #[cfg(feature = "horizon-mesh-probe")]
    fn edit_stream(&mut self, hit: Hit, place: bool, head: Vec3) -> bool {
        if self.demo_save_fault {
            return false;
        }
        let Some(stream) = self.stream.as_ref() else {
            return false;
        };
        let Some(overlay) = self.stream_edits.as_ref() else {
            return false;
        };
        let (target, after) = if place {
            let Some((target, material)) = self.placement(&hit) else {
                return false;
            };
            (target, Some(material))
        } else {
            (hit.cell, None)
        };
        if !(0..=*Y.end()).contains(&target[1])
            || !stream.contains(target)
            || (!place && self.voxel(target).is_none())
        {
            return false;
        }

        if Self::edit_obstructs_player(target, head, place) {
            return false;
        }
        let base = stream.get(target);
        if after != base && overlay.len() >= MAX_EDITS && !overlay.contains_key(&target) {
            return false;
        }
        let overlay = self.stream_edits.as_mut().expect("checked editable");
        let previous = if after == base {
            overlay.remove(&target)
        } else {
            overlay.insert(target, after)
        };
        if let Some(store) = &self.demo_save
            && let Err(error) = store.commit(overlay)
        {
            if let Some(value) = previous {
                overlay.insert(target, value);
            } else {
                overlay.remove(&target);
            }
            self.demo_save_fault = true;
            crate::info(format_args!("Generated demo edit not saved: {error:#}"));
            return false;
        }
        self.mesh_cache.get_mut().dirty_block(target);
        true
    }

    #[cfg(feature = "horizon-mesh-probe")]
    fn edit_obstructs_player(target: [i32; 3], head: Vec3, place: bool) -> bool {
        let min = ORIGIN + IVec3::from_array(target).as_vec3() * BLOCK;
        let max = min + Vec3::splat(BLOCK);
        let under_player = head.x + RADIUS > min.x
            && head.x - RADIUS < max.x
            && head.z + RADIUS > min.z
            && head.z - RADIUS < max.z;
        let feet = head.y - 1.35;
        // Don't place through the body or break a block the player may be
        // standing on while the demo uses grounded stepping rather than gravity.
        under_player
            && if place {
                min.y < head.y + 0.45 && max.y > feet - BLOCK * 0.5
            } else {
                min.y <= feet + BLOCK * 0.5 && max.y >= feet - BLOCK
            }
    }

    fn set(&mut self, p: [i32; 3], value: Option<u16>) {
        #[cfg(not(feature = "horizon-chunk-probe"))]
        self.changes.insert(p, value);
        #[cfg(feature = "horizon-chunk-probe")]
        self.grid.set(p, value).expect("validated XR edit");
    }

    fn persist(&self, _p: [i32; 3]) {
        #[cfg(feature = "horizon-mesh-probe")]
        self.mesh_cache.borrow_mut().dirty_block(_p);
        #[cfg(feature = "horizon-chunk-probe")]
        if let Some(writer) = &self.writer
            && let Some((key, chunk)) = self.grid.snapshot(_p)
        {
            writer.enqueue(key, chunk);
        }
    }

    pub(crate) fn center(cell: [i32; 3]) -> Vec3 {
        ORIGIN + (IVec3::from_array(cell).as_vec3() + Vec3::splat(0.5)) * BLOCK
    }
}

pub(crate) struct Hit {
    pub(crate) cell: [i32; 3],
    prior: Option<[i32; 3]>,
}

#[cfg(feature = "horizon-mesh-probe")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlacementFace {
    axis: usize,
    sign: i32,
}
#[cfg(feature = "horizon-mesh-probe")]
impl PlacementFace {
    pub(crate) fn axis(self) -> usize {
        self.axis
    }

    pub(crate) fn direction(self) -> [f32; 3] {
        let mut value = [0.; 3];
        value[self.axis] = self.sign as f32;
        value
    }
}
#[cfg(feature = "horizon-mesh-probe")]
impl Hit {
    #[cfg(feature = "horizon-live-solo")]
    pub(crate) fn from_face(cell: [i32; 3], normal: [i32; 3]) -> Self {
        Self {
            cell,
            prior: Some(std::array::from_fn(|i| cell[i] + normal[i])),
        }
    }

    pub(crate) fn placement_face(&self) -> Option<PlacementFace> {
        let prior = self.prior?;
        let delta: [i32; 3] = std::array::from_fn(|i| prior[i] - self.cell[i]);
        let axis = delta.iter().position(|&n| n != 0)?;
        (delta[axis].abs() == 1 && delta.iter().filter(|&&n| n != 0).count() == 1).then_some(
            PlacementFace {
                axis,
                sign: delta[axis],
            },
        )
    }
}

#[derive(Default)]
pub(crate) struct Player {
    yaw: f32,
    offset: Vec3,
    last_time: Option<i64>,
    snap: bool,
    editing: [bool; 2],
    jump_requested: bool,
    initialized: bool,
    #[cfg(all(target_os = "android", horizon_relief, feature = "horizon-mesh-probe"))]
    step_distance: f32,
    #[cfg(feature = "horizon-mesh-probe")]
    foot_level: i32,
    #[cfg(feature = "horizon-mesh-probe")]
    shown_rise: f32,
    #[cfg(feature = "horizon-live-solo")]
    live_feet_y: f32,
    #[cfg(feature = "horizon-live-solo")]
    live_motion: crate::solo_motion::Motion,
}

impl Player {
    pub(crate) fn transform(&self) -> Mat4 {
        Mat4::from_rotation_translation(Quat::from_rotation_y(self.yaw), self.offset)
    }

    pub(crate) fn align(&mut self, eye: Vec3, forward: Vec3) {
        let forward = horizontal(forward);
        self.yaw = forward.x.atan2(-forward.z);
        self.offset = -(Quat::from_rotation_y(self.yaw) * eye);
        self.last_time = None;
        self.snap = true;
        self.initialized = true;
        #[cfg(feature = "horizon-mesh-probe")]
        {
            self.foot_level = 0;
            self.shown_rise = 0.;
        }
    }

    #[cfg(feature = "horizon-live-solo")]
    pub(crate) fn align_live(&mut self, eye: Vec3, forward: Vec3, spawn: Vec3) {
        self.align(eye, forward);
        self.offset += spawn;
        self.live_feet_y = spawn.y;
        self.live_motion = Default::default();
    }

    #[cfg(feature = "horizon-live-solo")]
    pub(crate) fn live_feet(&self, head: Vec3) -> Vec3 {
        head.with_y(self.live_feet_y)
    }

    #[cfg(feature = "horizon-live-solo")]
    pub(crate) fn live_contact(&self) -> (bool, bool) {
        (
            self.live_motion.grounded,
            self.live_motion.horizontal_collision,
        )
    }

    pub(crate) fn tick(
        &mut self,
        arena: &Arena,
        eye: Vec3,
        forward: Vec3,
        axes: [Vec2; 2],
        time: i64,
        recenter: bool,
    ) {
        if !self.initialized || recenter {
            self.align(eye, forward);
        }
        let dt = self.frame_delta(time);
        let turn = axes[1].x;
        if turn.abs() < 0.25 {
            self.snap = false;
        }
        if turn.abs() > 0.70 && !self.snap {
            let pivot = self.transform().transform_point3(eye);
            self.yaw -= turn.signum() * std::f32::consts::FRAC_PI_6;
            self.offset = pivot - Quat::from_rotation_y(self.yaw) * eye;
            self.snap = true;
        }
        let input = axes[0];
        let strength = ((input.length().clamp(0., 1.) - 0.20) / 0.80).max(0.);
        let input = input.try_normalize().unwrap_or(Vec2::ZERO) * strength;
        let jump = std::mem::take(&mut self.jump_requested);
        self.walk(arena, eye, forward, input, dt, jump);
    }

    #[cfg(all(feature = "horizon-mesh-probe", any(target_os = "android", test)))]
    pub(crate) fn tick_touch(
        &mut self,
        arena: &Arena,
        heading: Vec3,
        input: Vec2,
        time: i64,
        jump: bool,
    ) {
        if !self.initialized {
            self.align(Vec3::ZERO, Vec3::NEG_Z);
        }
        let dt = self.frame_delta(time);
        // The touch joystick has already applied its movement threshold.
        self.walk(arena, Vec3::ZERO, heading, input, dt, jump);
    }

    fn frame_delta(&mut self, time: i64) -> f32 {
        self.last_time.replace(time).map_or(0., |prev| {
            time.saturating_sub(prev).clamp(0, 40_000_000) as f32 * 1.0e-9
        })
    }

    fn walk(&mut self, arena: &Arena, eye: Vec3, forward: Vec3, input: Vec2, dt: f32, _jump: bool) {
        let direction = horizontal(self.transform().transform_vector3(forward));
        let delta = (direction.cross(Vec3::Y) * input.x + direction * input.y) * SPEED * dt;
        let mut position = self.transform().transform_point3(eye);
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &arena.live {
            let feet = self.live_feet(position);
            let accepted = self
                .live_motion
                .advance(feet, delta, dt, _jump, |lo, hi| live.occupancy(lo, hi));
            self.offset += accepted;
            self.live_feet_y += accepted.y;
            return;
        }

        #[cfg(all(target_os = "android", horizon_relief, feature = "horizon-mesh-probe"))]
        let before = position;
        for d in [Vec3::X * delta.x, Vec3::Z * delta.z] {
            #[cfg(feature = "horizon-mesh-probe")]
            if arena.is_preview() {
                if d != Vec3::ZERO
                    && let Some(level) = arena.preview_step(position + d, self.foot_level)
                {
                    self.foot_level = level;
                    self.offset += d;
                    position += d;
                }
                continue;
            }
            if arena.clear(position + d) {
                self.offset += d;
                position += d;
            }
        }
        #[cfg(all(target_os = "android", horizon_relief, feature = "horizon-mesh-probe"))]
        {
            self.step_distance += before.distance(position);
            if self.step_distance >= 0.78 {
                self.step_distance %= 0.78;
                let local = (position - ORIGIN).with_y(self.foot_level as f32 * BLOCK * 0.5 - 0.02);
                if let Some(block) = arena.voxel((local / BLOCK).floor().as_ivec3().to_array()) {
                    crate::android_relief::play(block, 0);
                }
            }
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if arena.is_preview() {
            let goal = self.foot_level as f32 * BLOCK * 0.5;
            // Blend apparent height instead of lifting the camera in one frame.
            let rise = (goal - self.shown_rise).clamp(-1.6 * dt, 1.6 * dt);
            self.shown_rise += rise;
            self.offset.y += rise;
        }
    }

    pub(crate) fn edit_edges(&mut self, buttons: [bool; 2]) -> [bool; 2] {
        let prior = std::mem::replace(&mut self.editing, buttons);
        [buttons[0] && !prior[0], buttons[1] && !prior[1]]
    }

    #[cfg(feature = "horizon-mesh-probe")]
    pub(crate) fn request_jump(&mut self) {
        self.jump_requested = true;
    }

    pub(crate) fn pause(&mut self) {
        self.jump_requested = false;
        self.last_time = None;
        self.snap = true;
        self.editing = [true; 2]; // A held trigger must be released after resuming.
    }
}

fn horizontal(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0., v.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn lateral_stick_crosses_a_tile_seam_and_reaches_the_second_arch() {
        use crate::preview_stream::tests::publish_worker_reply;
        for side in [-1, 1] {
            let mut scene = Arena::default();
            let mut sample = SampleSwitch::new().unwrap();
            sample.update(Some(false), &mut scene);
            assert!(sample.update(Some(true), &mut scene));
            assert!(publish_worker_reply(
                scene.stream.as_mut().unwrap(),
                side * 4,
                0
            ));
            let mut player = Player::default();
            let input = [Vec2::X * side as f32, Vec2::ZERO];
            for i in 0..270 {
                player.tick(
                    &scene,
                    Vec3::ZERO,
                    Vec3::NEG_Z,
                    input,
                    i * 30_000_000,
                    false,
                );
            }
            let at = player.transform().transform_point3(Vec3::ZERO);
            let block = (at.x / BLOCK).floor() as i32;
            assert!(block.abs() >= 16, "{at:?}");
            if side > 0 {
                assert!(publish_worker_reply(
                    scene.stream.as_mut().unwrap(),
                    block,
                    0
                ));
                assert_eq!(scene.voxel([33, 3, 4]), Some(3));
            } else {
                assert_eq!(
                    scene.voxel([-29, 2, 4]),
                    Some(crate::preview_registry::LOG_Y)
                );
            }
            let last_column = if side > 0 { 33 } else { -29 };
            for i in 270..545 {
                player.tick(
                    &scene,
                    Vec3::ZERO,
                    Vec3::NEG_Z,
                    input,
                    i * 30_000_000,
                    false,
                );
            }
            let at = player.transform().transform_point3(Vec3::ZERO);
            assert!(
                at.x * side as f32 > (last_column as f32 + 0.5).abs() * BLOCK,
                "{at:?}"
            );
            assert!(at.z.abs() < 0.001, "{at:?}");
        }
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn phone_walk_continues_past_the_previous_eastern_edge() {
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::new().unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        let mut player = Player::default();
        for frame in 0..1050 {
            player.tick_touch(&scene, Vec3::NEG_Z, Vec2::X, frame * 30_000_000, false);
            let eye = player.transform().transform_point3(Vec3::ZERO);
            let x = (eye.x / BLOCK).floor() as i32;
            crate::preview_stream::tests::keep_up_with_player(scene.stream.as_mut().unwrap(), x, 0);
        }
        let eye = player.transform().transform_point3(Vec3::ZERO);
        assert!(eye.x > 40. && eye.z.abs() < 0.001, "{eye:?}");
        assert!(!scene.mesh().is_empty());
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn place_and_break_past_the_old_edge_survives_tile_unload() {
        use crate::preview_stream::tests::keep_up_with_player;
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::new().unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        keep_up_with_player(scene.stream.as_mut().unwrap(), 60, 0);

        let column = Arena::center([63, 3, 0]);
        let position = column - Vec3::X * 1.6;
        let view = (column - position + Vec3::NEG_Y * 1.25).normalize();
        let hit = scene.hit(position, view).expect("aim reaches ground");
        let target = hit.prior.expect("a block face was entered");
        assert!(target[0] > 47);
        assert_eq!(scene.voxel(target), None);
        let mesh_before = scene.mesh();
        assert!(scene.edit(hit, true, position));
        assert_eq!(scene.voxel(target), Some(3));
        assert_ne!(scene.mesh(), mesh_before);

        keep_up_with_player(scene.stream.as_mut().unwrap(), -70, 0);
        assert_eq!(scene.voxel(target), None, "outside the window");
        keep_up_with_player(scene.stream.as_mut().unwrap(), 60, 0);
        assert_eq!(scene.voxel(target), Some(3));

        let ray = (Arena::center(target) - position).normalize();
        let hit = scene.hit(position, ray).unwrap();
        assert_eq!(hit.cell, target);
        let outline = scene
            .highlight(hit.cell)
            .expect("placed block has an outline");
        assert!(
            outline
                .model
                .transform_point3(Vec3::ZERO)
                .abs_diff_eq(Arena::center(target), 1e-5)
        );
        assert!(scene.edit(hit, false, position));
        assert!(scene.highlight(target).is_none());
        assert_ne!(scene.hit(position, ray).map(|h| h.cell), Some(target));
        assert_eq!(scene.voxel(target), None);
        assert_eq!(scene.mesh(), mesh_before);
        assert!(scene.stream_edits.as_ref().unwrap().is_empty());
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn generated_demo_round_trip_is_separate_from_arena() {
        let root = demo_test_dir("restart");
        let regions = root.join("region");
        std::fs::create_dir_all(&regions).unwrap();
        let sentinel = regions.join("r.0.0.mca");
        std::fs::write(&sentinel, b"unchanged arena fixture").unwrap();
        let (placed, removed, mesh) = {
            let mut scene = Arena::default();
            let mut sample = SampleSwitch::with_storage(Some(&regions)).unwrap();
            sample.update(Some(false), &mut scene);
            assert!(sample.update(Some(true), &mut scene));
            assert!(!scene.demo_save_fault());
            let mut cells = (-12..12)
                .flat_map(|x| (-20..-1).map(move |z| [x, 0, z]))
                .filter(|&p| scene.stream.as_ref().unwrap().contains(p));
            let removed = cells.clone().find(|&p| scene.voxel(p).is_some()).unwrap();
            let placed = cells.find(|&p| scene.voxel(p).is_none()).unwrap();
            let head = Vec3::new(0., 0., 8.);
            assert!(scene.edit(
                Hit {
                    cell: removed,
                    prior: None
                },
                false,
                head
            ));
            scene.select_build_block(Block::CraftingTable);
            assert!(scene.edit(
                Hit {
                    cell: [placed[0], -1, placed[2]],
                    prior: Some(placed)
                },
                true,
                head
            ));
            // Model a second activity without disturbing the current writer.
            assert!(Store::open(&regions).is_err());
            (placed, removed, scene.mesh())
        };
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::with_storage(Some(&regions)).unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        assert_eq!(
            scene.voxel(placed),
            Some(crate::preview_registry::CRAFTING_TABLE)
        );
        let origin = Arena::center(placed) + Vec3::Y * 1.5;
        let hit = scene.hit(origin, Vec3::NEG_Y).expect("station ray");
        assert!(scene.is_workbench(&hit));
        assert_eq!(scene.voxel(removed), None);
        assert_eq!(scene.mesh(), mesh);
        assert_eq!(std::fs::read(sentinel).unwrap(), b"unchanged arena fixture");
        drop(scene);
        drop(sample);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn truncated_demo_snapshot_is_preserved_and_scene_is_read_only() {
        let root = demo_test_dir("corrupt");
        let dir = root.join("generated-demo");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("edits-v1.bin");
        let truncated = b"HZDEMO01\x01\0\0\0";
        std::fs::write(&file, truncated).unwrap();
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::with_storage(Some(&root.join("region"))).unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        assert!(scene.demo_save_fault());
        let target = [0, 0, 0];
        assert!(!scene.edit(
            Hit {
                cell: [0, -1, 0],
                prior: Some(target)
            },
            true,
            Vec3::Z * 4.
        ));
        assert_eq!(std::fs::read(file).unwrap(), truncated);
        drop(scene);
        drop(sample);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(feature = "horizon-mesh-probe")]
    fn demo_test_dir(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "horizon-demo-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ))
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn phone_pitch_and_clicked_face_agree_for_logs_in_streamed_terrain() {
        use crate::preview_registry::{LOG_Y, LOG_Z};
        let root = demo_test_dir("stream-log-axis");
        let regions = root.join("region");
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::with_storage(Some(&regions)).unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        scene.select_build_block(Block::OakLog);
        let cell = [0, 0, 0];
        let center = Arena::center(cell);
        let player = Vec3::new(-1.5, 0., 0.5);
        // Downward phone look selects the floor top, then level look selects
        // the exposed south side of the placed log, on the same saved map.
        let top = scene
            .hit(
                center + Vec3::new(0.0, 1.0, 0.75),
                Vec3::new(0., -1.31, -0.75),
            )
            .unwrap();
        assert_eq!(top.prior, Some(cell));
        assert_eq!(top.placement_face().unwrap().axis(), 1);
        let outline = scene.selection(&top).unwrap().model;
        assert!(outline.y_axis.length() < outline.x_axis.length() * 0.01);
        assert!(scene.edit(top, true, player));
        let side = scene.hit(center + Vec3::Z, Vec3::NEG_Z).unwrap();
        assert_eq!(side.prior, Some([0, 0, 1]));
        assert_eq!(side.placement_face().unwrap().axis(), 2);
        let outline = scene.selection(&side).unwrap().model;
        assert!(outline.z_axis.length() < outline.x_axis.length() * 0.01);
        assert!(scene.edit(side, true, player));
        drop(scene);
        drop(sample);
        let mut reloaded = Arena::default();
        let mut sample = SampleSwitch::with_storage(Some(&regions)).unwrap();
        sample.update(Some(false), &mut reloaded);
        assert!(sample.update(Some(true), &mut reloaded));
        assert_eq!(reloaded.voxel(cell), Some(LOG_Y));
        assert_eq!(reloaded.voxel([0, 0, 1]), Some(LOG_Z));
        drop(reloaded);
        drop(sample);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn stream_edits_protect_the_player_floor_and_unloaded_tiles() {
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::new().unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        let player = Vec3::new(0.31, 0., 0.31);
        let floor = scene.hit(player, Vec3::NEG_Y).unwrap();
        assert_eq!(floor.cell, [0, -1, 0]);
        assert!(!scene.edit(floor, true, player));
        let floor = scene.hit(player, Vec3::NEG_Y).unwrap();
        assert!(!scene.edit(floor, false, player));
        assert_eq!(scene.voxel([0, -1, 0]), Some(2));
        let unavailable = Hit {
            cell: [111, -1, 1],
            prior: Some([111, 0, 1]),
        };
        assert!(!scene.edit(unavailable, true, player));
        assert!(scene.stream_edits.as_ref().unwrap().is_empty());
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn sample_button_is_edge_triggered_and_preserves_arena_and_demo_separately() {
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::new().unwrap();
        let cell = [1, 0, -6];
        scene.set(cell, Some(3));
        scene.persist(cell);
        let arena_mesh = scene.mesh();
        assert!(
            !sample.update(Some(true), &mut scene),
            "latch must first see a release"
        );
        assert!(!sample.update(Some(false), &mut scene));
        assert!(sample.update(Some(true), &mut scene));
        assert!(sample.active);
        assert!(scene.is_preview());
        assert_eq!(scene.voxel([0, 2, -8]), Some(3), "bundled stone wall");
        assert_eq!(scene.voxel([0, -1, 0]), Some(2), "bundled floor pattern");
        assert_eq!(
            scene.voxel([-4, 1, -5]),
            Some(crate::preview_registry::LOG_Y)
        );
        assert_eq!(
            scene.voxel([0, 4, -5]),
            Some(crate::preview_registry::LOG_X)
        );
        assert_eq!(
            scene.voxel([3, 4, -3]),
            Some(crate::preview_registry::LOG_Z)
        );
        let preview_mesh = scene.mesh();
        for layer in [
            crate::preview_registry::BARK,
            crate::preview_registry::RINGS,
        ] {
            assert!(preview_mesh.chunks_exact(24).any(|vertex| {
                u16::from_le_bytes([vertex[16], vertex[17]])
                    == horizon_assets::terrain_vertex::OPAQUE_LAYER | layer
            }));
        }
        assert_eq!(scene.voxel(cell), None);
        let hit = Hit {
            cell: [0, 2, -8],
            prior: Some([0, 2, -7]),
        };
        assert!(scene.edit(hit, false, Vec3::ZERO));
        assert_eq!(scene.voxel([0, 2, -8]), None);
        assert!(
            !sample.update(Some(true), &mut scene),
            "held button must not repeat"
        );
        assert!(!sample.update(None, &mut scene));
        assert!(
            !sample.update(Some(true), &mut scene),
            "held button after resume must not toggle"
        );
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        assert!(!sample.active);
        assert!(!scene.is_preview());
        assert_eq!(scene.voxel(cell), Some(3));
        assert_eq!(scene.mesh(), arena_mesh);
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        assert_eq!(
            scene.voxel([0, 2, -8]),
            None,
            "demo edit survives scene switch"
        );
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn preview_walking_ascends_descends_and_stops_before_wall() {
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::new().unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        let mut player = Player::default();
        let mut max_height = 0.0_f32;
        let mut heights = Vec::new();
        for frame in 0..320 {
            player.tick(
                &scene,
                Vec3::ZERO,
                Vec3::NEG_Z,
                [Vec2::Y, Vec2::ZERO],
                frame * 20_000_000,
                false,
            );
            max_height = max_height.max(player.transform().w_axis.y);
            heights.push(player.foot_level);
        }
        let max_level = heights.iter().position(|&y| y == 2).unwrap();
        assert!(heights[..max_level].contains(&1));
        assert!(heights[max_level..].contains(&1));
        assert!((max_height - BLOCK).abs() < 0.001);
        let at = player.transform().w_axis.truncate();
        // The near face of block z=-8 is at z=-7. Leave radius clearance.
        let wall_stop = -7. * BLOCK + RADIUS;
        assert!(
            (wall_stop..wall_stop + 0.03).contains(&at.z),
            "player stopped at {}, expected {}",
            at.z,
            wall_stop
        );
        assert_eq!(player.foot_level, 1);
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn rays_cross_empty_half_of_slab_and_hit_solid_half() {
        let mut scene = Arena::default();
        let mut sample = SampleSwitch::new().unwrap();
        sample.update(Some(false), &mut scene);
        assert!(sample.update(Some(true), &mut scene));
        let launch = ORIGIN + Vec3::new(1.5, 0.25, -2.5) * BLOCK;
        assert_eq!(scene.hit(launch, Vec3::NEG_X).unwrap().cell, [0, 0, -3]);
        assert!(
            scene
                .hit(launch + Vec3::Y * (0.50 * BLOCK), Vec3::NEG_X)
                .is_none()
        );
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn small_touch_input_moves_without_changing_the_vr_deadzone() {
        let scene = Arena::default();
        let mut touch = Player::default();
        let mut vr = Player::default();
        let input = Vec2::Y * 0.1;
        for i in 0..10 {
            touch.tick_touch(&scene, Vec3::NEG_Z, input, i * 30_000_000, false);
            vr.tick(
                &scene,
                Vec3::ZERO,
                Vec3::NEG_Z,
                [input, Vec2::ZERO],
                i * 30_000_000,
                false,
            );
        }
        assert!(touch.transform().transform_point3(Vec3::ZERO).z < -0.035);
        assert_eq!(vr.transform().transform_point3(Vec3::ZERO), Vec3::ZERO);
    }

    #[test]
    fn aligns_to_initial_heading_and_snap_turn_preserves_head_position() {
        let arena = Arena::default();
        let mut p = Player::default();
        let eye = Vec3::new(2., 1.4, 1.);
        p.tick(&arena, eye, Vec3::X, [Vec2::ZERO; 2], 0, false);
        assert!(
            p.transform()
                .transform_point3(eye)
                .abs_diff_eq(Vec3::ZERO, 1e-5)
        );
        assert!(
            p.transform()
                .transform_vector3(Vec3::X)
                .abs_diff_eq(Vec3::NEG_Z, 1e-5)
        );
        p.tick(&arena, eye, Vec3::X, [Vec2::ZERO, Vec2::X], 1, false);
        assert!(
            p.transform()
                .transform_point3(eye)
                .abs_diff_eq(Vec3::ZERO, 1e-5)
        );
        let turn = p.yaw;
        p.tick(&arena, eye, Vec3::X, [Vec2::ZERO, Vec2::X], 2, false);
        assert_eq!(p.yaw, turn);
    }

    #[test]
    fn stick_movement_obeys_world_boundary_and_pauses_cleanly() {
        let arena = Arena::default();
        let mut p = Player::default();
        let input = [Vec2::Y, Vec2::ZERO];
        for i in 0..300 {
            p.tick(
                &arena,
                Vec3::ZERO,
                Vec3::NEG_Z,
                input,
                i * 30_000_000,
                false,
            );
        }
        let at = p.transform().transform_point3(Vec3::ZERO);
        assert!((-7.30..-7.15).contains(&at.z), "{at:?}");
        p.pause();
        p.tick(
            &arena,
            Vec3::ZERO,
            Vec3::NEG_Z,
            [Vec2::NEG_Y, Vec2::ZERO],
            60_000_000_000,
            false,
        );
        assert_eq!(at, p.transform().transform_point3(Vec3::ZERO));
    }

    #[cfg(feature = "horizon-chunk-probe")]
    #[test]
    fn player_edits_reload_into_the_world_and_change_the_rendered_mesh() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-xr-arena-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let saved_mesh = {
            let mut arena = Arena::default();
            arena.load(dir.clone()).unwrap();
            let initial = arena.mesh();
            let hit = arena.hit(Vec3::new(-1.5, 0., -0.5), Vec3::NEG_Z).unwrap();
            assert!(arena.edit(hit, false, Vec3::ZERO));
            let hit = arena.hit(Vec3::new(1.5, 0., 0.), Vec3::NEG_Y).unwrap();
            assert!(arena.edit(hit, true, Vec3::ZERO));
            let after = arena.mesh();
            assert_ne!(initial, after);
            after
        };
        let mut reloaded = Arena::default();
        reloaded.load(dir.clone()).unwrap();
        assert_eq!(reloaded.mesh(), saved_mesh);
        assert_eq!(Arena::default().load(dir.clone()).unwrap_err().0, 2);
        drop(reloaded);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn wood_placed_by_raycast_keeps_axis_and_planks_after_arena_reload() {
        use crate::preview_registry::{LOG_X, LOG_Y, LOG_Z, OAK_PLANKS};
        let root = demo_test_dir("arena-wood");
        let center = Arena::center([2, 0, 0]);
        {
            let mut arena = Arena::default();
            arena.load(root.clone()).unwrap();
            arena.select_build_block(Block::OakLog);
            let player = Vec3::new(-1.5, 0., 0.5);
            for (origin, ray, cell, material) in [
                (center + Vec3::Y * 2.0, Vec3::NEG_Y, [2, 0, 0], LOG_Y),
                (center + Vec3::X * 1.8, Vec3::NEG_X, [3, 0, 0], LOG_X),
                (center + Vec3::Z * 1.1, Vec3::NEG_Z, [2, 0, 1], LOG_Z),
            ] {
                let hit = arena.hit(origin, ray).unwrap();
                assert_eq!(hit.prior, Some(cell));
                assert!(arena.edit(hit, true, player));
                assert_eq!(arena.voxel(cell), Some(material));
            }
            arena.select_build_block(Block::OakPlanks);
            let hit = arena.hit(center + Vec3::Y * 2.0, Vec3::NEG_Y).unwrap();
            assert!(arena.edit(hit, true, player));
        }
        let mut reloaded = Arena::default();
        reloaded.load(root.clone()).unwrap();
        for (cell, wood) in [
            ([2, 0, 0], LOG_Y),
            ([3, 0, 0], LOG_X),
            ([2, 0, 1], LOG_Z),
            ([2, 1, 0], OAK_PLANKS),
        ] {
            assert_eq!(reloaded.voxel(cell), Some(wood), "{cell:?}");
        }
        drop(reloaded);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn oak_slab_stays_a_half_block_after_arena_reload() {
        use crate::preview_shapes::{OAK_SLAB_BOTTOM, OAK_SLAB_TOP, solid};
        let root = demo_test_dir("arena-slab");
        let cases = [
            ([2, 0, 0], [2, -1, 0], OAK_SLAB_BOTTOM),
            ([2, 1, 1], [2, 2, 1], OAK_SLAB_TOP),
        ];
        {
            let mut arena = Arena::default();
            arena.load(root.clone()).unwrap();
            arena.select_build_block(Block::OakSlab);
            for (place, against, id) in cases {
                assert!(arena.edit(
                    Hit {
                        cell: against,
                        prior: Some(place)
                    },
                    true,
                    Vec3::new(-1.5, 0., 0.5)
                ));
                assert_eq!(arena.voxel(place), Some(id));
            }
        }
        let mut arena = Arena::default();
        arena.load(root.clone()).unwrap();
        for (place, _, id) in cases {
            assert_eq!(arena.voxel(place), Some(id));
            let [x, y, z] = place.map(|n| 2 * n);
            assert_eq!(solid([x, y, z], |p| arena.voxel(p)), id == OAK_SLAB_BOTTOM);
            assert_eq!(solid([x, y + 1, z], |p| arena.voxel(p)), id == OAK_SLAB_TOP);
        }
        drop(arena);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn stone_slab_stays_a_half_block_after_arena_reload() {
        use crate::preview_shapes::{SLAB_BOTTOM, SLAB_TOP, solid};
        let root = demo_test_dir("arena-stone-slab");
        let cases = [
            ([2, 0, 0], [2, -1, 0], SLAB_BOTTOM),
            ([2, 1, 1], [2, 2, 1], SLAB_TOP),
        ];
        {
            let mut arena = Arena::default();
            arena.load(root.clone()).unwrap();
            arena.select_build_block(Block::StoneSlab);
            for (place, against, id) in cases {
                assert!(arena.edit(
                    Hit {
                        cell: against,
                        prior: Some(place)
                    },
                    true,
                    Vec3::new(-1.5, 0., 0.5)
                ));
                assert_eq!(arena.voxel(place), Some(id));
            }
        }
        let mut arena = Arena::default();
        arena.load(root.clone()).unwrap();
        for (place, _, id) in cases {
            assert_eq!(arena.voxel(place), Some(id));
            let [x, y, z] = place.map(|n| 2 * n);
            assert_eq!(solid([x, y, z], |p| arena.voxel(p)), id == SLAB_BOTTOM);
            assert_eq!(solid([x, y + 1, z], |p| arena.voxel(p)), id == SLAB_TOP);
        }
        drop(arena);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    fn matching_slabs_merge_inside_the_aimed_cell_and_survive_restart() {
        use crate::preview_shapes::*;
        for generated in [false, true] {
            let root = demo_test_dir(if generated {
                "demo-double"
            } else {
                "arena-double"
            });
            let regions = root.join("region");
            let mut world = Arena::default();
            let open = |world: &mut Arena| {
                if generated {
                    let mut sample = SampleSwitch::with_storage(Some(&regions)).unwrap();
                    sample.update(Some(false), world);
                    assert!(sample.update(Some(true), world));
                } else {
                    world.load(regions.clone()).unwrap();
                }
            };
            open(&mut world);
            let safe_head = Vec3::new(-1.5, 0., 0.5);
            let cases = [
                (
                    [2, 3, 0],
                    Block::StoneSlab,
                    SLAB_BOTTOM,
                    STONE_SLAB_DOUBLE,
                    1,
                ),
                ([4, 3, 0], Block::OakSlab, OAK_SLAB_TOP, OAK_SLAB_DOUBLE, -1),
            ];
            for (p, block, single, double, sign) in cases {
                let mut support = p;
                support[1] -= sign;
                world.select_build_block(block);
                assert!(world.edit(
                    Hit {
                        cell: support,
                        prior: Some(p)
                    },
                    true,
                    safe_head
                ));
                assert_eq!(world.voxel(p), Some(single));

                let center = Arena::center(p);
                let sight = Vec3::Y * sign as f32;
                // Start in the empty half: this also exercises sub-voxel aiming in the arena.
                let origin = center + sight * (BLOCK * 0.25);
                let hit = world.hit(origin, -sight).unwrap();
                assert_eq!(hit.cell, p);
                assert_eq!(world.placement(&hit), Some((p, double)));

                world.select_build_block(if block == Block::StoneSlab {
                    Block::OakSlab
                } else {
                    Block::StoneSlab
                });
                assert_ne!(world.placement(&hit).map(|(target, _)| target), Some(p));
                world.select_build_block(block);
                let mut side = p;
                side[0] += 1;
                assert_eq!(
                    world
                        .placement(&Hit {
                            cell: p,
                            prior: Some(side)
                        })
                        .map(|(target, _)| target),
                    Some(side)
                );

                let mut above = p;
                above[1] += sign;
                let neighbor = world.voxel(above);
                assert!(world.edit(hit, true, safe_head));
                assert_eq!(world.voxel(p), Some(double));
                assert_eq!(world.voxel(above), neighbor);
            }
            drop(world);
            let mut world = Arena::default();
            open(&mut world);
            for (p, _, _, double, _) in cases {
                assert_eq!(world.voxel(p), Some(double));
                let [x, y, z] = p.map(|a| a * 2);
                for dy in [0, 1] {
                    assert!(solid([x, y + dy, z], |p| world.voxel(p)));
                }
                assert!(world.edit(
                    Hit {
                        cell: p,
                        prior: None
                    },
                    false,
                    safe_head
                ));
                assert_eq!(world.voxel(p), None);
            }
            drop(world);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[cfg(feature = "horizon-chunk-probe")]
    #[test]
    fn corrupt_region_leaves_the_temporary_arena_playable_and_original_bytes_untouched() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-xr-corrupt-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let region = dir.join("r.-1.-1.mca");
        let bad = b"incomplete region";
        std::fs::write(&region, bad).unwrap();
        let mut arena = Arena::default();
        assert_eq!(arena.load(dir.clone()).unwrap_err().0, 3);
        let target = arena.hit(Vec3::new(1.5, 0., 0.), Vec3::NEG_Y).unwrap();
        assert!(arena.edit(target, true, Vec3::ZERO));
        assert_eq!(std::fs::read(&region).unwrap(), bad);
        assert!(arena.writer.is_none());
        drop(arena);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_block_faces_and_edits_without_damaging_floor() {
        let mut arena = Arena::default();
        let ray_start = Vec3::new(-1.5, 0., -0.5);
        let hit = arena.hit(ray_start, Vec3::NEG_Z).unwrap();
        assert_eq!(hit.cell, [-3, 2, -7]);
        assert!(arena.edit(hit, false, Vec3::ZERO));
        assert_eq!(arena.voxel([-3, 2, -7]), None);
        let floor = arena.hit(Vec3::ZERO, Vec3::NEG_Y).unwrap();
        assert!(!arena.edit(floor, false, Vec3::ZERO));
        let floor = arena.hit(Vec3::new(1.5, 0., 0.), Vec3::NEG_Y).unwrap();
        assert!(arena.edit(floor, true, Vec3::ZERO));
        assert_eq!(arena.voxel([2, 0, 0]), Some(3));
        assert!(arena.hit(Vec3::ZERO, Vec3::Y).is_none());
    }
}
