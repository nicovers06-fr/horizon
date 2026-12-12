//! The native playtest uses Horizon's desktop creative-grid layout; input
//! adapters turn finger positions and a controller ray into the same slot ids.
use glam::{Mat4, Vec2, Vec3};

use crate::build_palette::Block;

#[path = "../../../crates/horizon-client/src/creative_layout.rs"]
mod layout;
pub(crate) const SIZE: Vec2 = Vec2::new(layout::WIDTH, layout::HEIGHT);
pub(crate) const CLOSE: usize = 999;
pub(crate) const ICON: usize = 1000;
const SIDE: f32 = 18.;
const CATALOG: [Block; 3] = [Block::Stone, Block::Dirt, Block::Grass];

#[derive(Default)]
pub(crate) struct Edge(bool);
impl Edge {
    pub(crate) fn update(&mut self, value: Option<bool>) -> bool {
        match value {
            None => self.0 = false,
            Some(false) => self.0 = true,
            Some(true) => return std::mem::take(&mut self.0),
        }
        false
    }
}

pub(crate) struct Inventory {
    pub(crate) open: bool,
    pub(crate) hotbar: [Option<Block>; 9],
    pub(crate) active: usize,
    held: Option<Block>,
    // The slot vacated by a hotbar click, available to return its item on close.
    source: Option<usize>,
}
impl Default for Inventory {
    fn default() -> Self {
        Self {
            open: false,
            hotbar: [
                Some(Block::Stone),
                Some(Block::Dirt),
                Some(Block::Grass),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            active: 0,
            held: None,
            source: None,
        }
    }
}

impl Inventory {
    pub(crate) fn block(&self) -> Option<Block> {
        self.hotbar[self.active]
    }

    pub(crate) fn cycle(&mut self) {
        self.active = (1..=9)
            .map(|d| (self.active + d) % 9)
            .find(|&slot| self.hotbar[slot].is_some())
            .unwrap_or(self.active);
    }

    pub(crate) fn toggle(&mut self) {
        if self.open {
            if let Some(slot) = self.source.take()
                && self.hotbar[slot].is_none()
            {
                self.hotbar[slot] = self.held;
            }
            self.held = None;
        }
        self.open = !self.open;
    }

    pub(crate) fn press(&mut self, slot: usize) {
        if slot == ICON || (slot == CLOSE && self.open) {
            self.toggle();
        } else if slot < 9 {
            if !self.open {
                self.active = slot;
            } else if self.held.is_some() {
                std::mem::swap(&mut self.held, &mut self.hotbar[slot]);
            } else {
                self.held = self.hotbar[slot].take();
                self.source = self.held.map(|_| slot);
            }
        } else if self.open
            && let Some(&block) = CATALOG.get(slot - layout::DISPLAY)
        {
            // Creative-grid items are copied to the cursor, never removed.
            if let Some(origin) = self.source.take()
                && self.hotbar[origin].is_none()
            {
                self.hotbar[origin] = self.held;
            }
            self.held = Some(block);
        }
    }

    pub(crate) fn at(&self, uv: Vec2) -> Option<usize> {
        if !self.open {
            return None;
        }
        if inside(uv, Vec2::new(173., 1.), Vec2::splat(18.)) {
            return Some(CLOSE);
        }
        (0..9)
            .chain(layout::DISPLAY..layout::DISPLAY + 45)
            .find(|&slot| inside(uv, slot_min(slot), Vec2::splat(SIDE)))
    }

    pub(crate) fn panel(
        &self,
        hover: Option<usize>,
        cursor: Option<Vec2>,
        emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
    ) {
        if !self.open {
            return;
        }
        emit(Vec2::ZERO, SIZE, [0.26, 0.26, 0.27, 1.]);
        emit(
            Vec2::splat(2.),
            SIZE - Vec2::splat(4.),
            [0.80, 0.80, 0.80, 1.],
        );
        emit(
            Vec2::new(9., 7.),
            Vec2::new(26., 9.),
            [0.56, 0.56, 0.56, 1.],
        );
        item(Vec2::new(16., 5.), 12., Block::Grass, emit);
        emit(
            Vec2::new(175., 18.),
            Vec2::new(14., 112.),
            [0.41, 0.41, 0.41, 1.],
        );
        emit(
            Vec2::new(176., 19.),
            Vec2::new(12., 14.),
            [0.59, 0.59, 0.59, 1.],
        );
        for slot in (layout::DISPLAY..layout::DISPLAY + 45).chain(0..9) {
            let block = if slot < 9 {
                self.hotbar[slot]
            } else {
                CATALOG.get(slot - layout::DISPLAY).copied()
            };
            slot_art(
                slot_min(slot),
                block,
                hover == Some(slot),
                slot == self.active,
                emit,
            );
        }
        let close = if hover == Some(CLOSE) {
            [0.72, 0.23, 0.23, 1.]
        } else {
            [0.35, 0.35, 0.35, 1.]
        };
        emit(Vec2::new(176., 3.), Vec2::splat(13.), close);
        for i in 0..7 {
            let p = i as f32;
            emit(Vec2::new(179. + p, 6. + p), Vec2::splat(1.3), [1.; 4]);
            emit(Vec2::new(185. - p, 6. + p), Vec2::splat(1.3), [1.; 4]);
        }
        if let Some(cursor) = cursor {
            if let Some(held) = self.held {
                // Keep the hovered slot center visible under a carried item.
                item(
                    (cursor + Vec2::new(5., -10.)).clamp(Vec2::ZERO, SIZE - Vec2::splat(12.)),
                    12.,
                    held,
                    emit,
                );
            }
            emit(
                cursor - Vec2::splat(1.5),
                Vec2::splat(3.),
                [1., 0.93, 0.36, 1.],
            );
        }
    }
}

pub(crate) fn inside(point: Vec2, origin: Vec2, size: Vec2) -> bool {
    point.cmpge(origin).all() && point.cmplt(origin + size).all()
}

fn slot_min(slot: usize) -> Vec2 {
    let (x, y) = layout::tab_slot_position(slot).expect("known creative slot");
    Vec2::new(x - 1., y - 1.)
}

pub(crate) fn slot_art(
    at: Vec2,
    block: Option<Block>,
    hover: bool,
    selected: bool,
    emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
) {
    let outline = if selected {
        [1., 0.94, 0.59, 1.]
    } else {
        [0.33, 0.33, 0.34, 1.]
    };
    emit(at, Vec2::splat(18.), outline);
    let bg = if hover {
        [0.91, 0.91, 0.91, 1.]
    } else {
        [0.56, 0.56, 0.56, 1.]
    };
    let inset = if selected { 2. } else { 1. };
    emit(at + Vec2::splat(inset), Vec2::splat(18. - 2. * inset), bg);
    if let Some(block) = block {
        item(at + Vec2::splat(4.), 10., block, emit);
    }
}

fn item(at: Vec2, size: f32, block: Block, emit: &mut impl FnMut(Vec2, Vec2, [f32; 4])) {
    let [r, g, b, a] = block.color();
    emit(at, Vec2::splat(size), [r * 0.56, g * 0.56, b * 0.56, a]);
    emit(at, Vec2::new(size, size * 0.29), [r, g, b, a]);
    if block == Block::Grass {
        let [r, g, b, a] = Block::Dirt.color();
        emit(
            at + Vec2::Y * size * 0.29,
            Vec2::new(size, size * 0.71),
            [r * 0.7, g * 0.7, b * 0.7, a],
        );
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Wrist {
    center: Vec3,
    right: Vec3,
    down: Vec3,
}
impl Wrist {
    const METRES: f32 = 0.00185;
    pub(crate) fn from_grip(grip: Mat4, head: Vec3) -> Option<Self> {
        let center = grip.transform_point3(Vec3::new(0., 0.09, 0.13));
        let toward = (head - center).try_normalize()?;
        let right = Vec3::Y.cross(toward).try_normalize().unwrap_or(Vec3::X);
        let down = right.cross(toward).normalize();
        Some(Self {
            center,
            right,
            down,
        })
    }

    pub(crate) fn point(self, uv: Vec2) -> Vec3 {
        let p = (uv - SIZE * 0.5) * Self::METRES;
        self.center + self.right * p.x + self.down * p.y
    }

    pub(crate) fn aim(self, origin: Vec3, ray: Vec3) -> Option<(Vec2, Vec3)> {
        let ray = ray.try_normalize()?;
        let normal = self.down.cross(self.right);
        let denom = normal.dot(ray);
        if denom.abs() < 0.001 {
            return None;
        }
        let t = (self.center - origin).dot(normal) / denom;
        if !(0.02..=2.).contains(&t) {
            return None;
        }
        let world = origin + ray * t;
        let delta = world - self.center;
        let uv = Vec2::new(delta.dot(self.right), delta.dot(self.down)) / Self::METRES + SIZE * 0.5;
        inside(uv, Vec2::ZERO, SIZE).then_some((uv, world))
    }
}

pub(crate) struct VrPanel {
    pub(crate) wrist: Wrist,
    pub(crate) hover: Option<usize>,
    pub(crate) cursor: Option<Vec2>,
    pub(crate) ray: Option<(Vec3, Vec3)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creative_click_copies_to_cursor_and_hotbar_without_emptying_catalog() {
        let mut i = Inventory::default();
        i.press(ICON);
        i.press(layout::DISPLAY + 1);
        i.press(4);
        assert_eq!(i.hotbar[4], Some(Block::Dirt));
        i.press(layout::DISPLAY + 1);
        i.press(6);
        assert_eq!(i.hotbar[6], Some(Block::Dirt));
        i.press(4);
        i.press(CLOSE);
        assert_eq!(i.hotbar[4], Some(Block::Dirt));
        i.press(6);
        assert_eq!(i.block(), Some(Block::Dirt));
    }
    #[test]
    fn tracked_right_ray_hits_the_same_slots_as_flat_input() {
        let grip = Mat4::from_translation(Vec3::new(-0.2, 1.2, -0.5));
        let wrist = Wrist::from_grip(grip, Vec3::new(0., 1.7, 0.)).unwrap();
        let mut i = Inventory::default();
        i.toggle();
        let origin = Vec3::new(0.25, 1.4, -0.25);
        for slot in [layout::DISPLAY, layout::DISPLAY + 32, 0, 8] {
            let uv = slot_min(slot) + Vec2::splat(9.);
            let point = wrist.point(uv);
            let (tracked, hit) = wrist.aim(origin, point - origin).unwrap();
            assert!(hit.abs_diff_eq(point, 1e-5));
            assert_eq!(i.at(tracked), Some(slot));
            assert!(wrist.aim(origin, origin - point).is_none());
        }
        assert!(
            wrist
                .aim(origin, wrist.point(SIZE + Vec2::ONE) - origin)
                .is_none()
        );
    }
    #[test]
    fn trigger_requires_release_after_tracking_loss() {
        let mut e = Edge::default();
        assert!(!e.update(Some(true)));
        assert!(!e.update(Some(false)));
        assert!(e.update(Some(true)));
        assert!(!e.update(Some(true)));
        assert!(!e.update(None));
        assert!(!e.update(Some(true)));
    }
}
