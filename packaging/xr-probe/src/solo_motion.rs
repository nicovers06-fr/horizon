//! Shared live Solo movement, separate from the bounded demo's fixed floor.
use crate::world::BLOCK;
use glam::Vec3;
const HALF: f32 = BLOCK * 0.5;
const RADIUS: f32 = BLOCK * 0.30;
const HEIGHT: f32 = BLOCK * 1.80;
const EPS: f32 = 0.001;
const GRAVITY: f32 = 8.0;
const JUMP_SPEED: f32 = 3.45;

#[derive(Default)]
pub(crate) struct Motion {
    velocity: f32,
    pub(crate) grounded: bool,
    pub(crate) horizontal_collision: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Occupancy {
    Free,
    Solid,
    Unknown,
}
fn occupancy(feet: Vec3, check: &impl Fn(Vec3, Vec3) -> Occupancy) -> Occupancy {
    let lo = feet - Vec3::new(RADIUS, -EPS, RADIUS);
    let hi = feet + Vec3::new(RADIUS, HEIGHT - EPS, RADIUS);
    check(lo, hi)
}

#[cfg(test)]
fn grid(min: Vec3, max: Vec3, cell: &impl Fn([i32; 3]) -> Option<bool>) -> Occupancy {
    let lo = (min / HALF).floor().as_ivec3();
    let hi = (max / HALF).floor().as_ivec3();
    let mut unknown = false;
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                match cell([x, y, z]) {
                    Some(true) => return Occupancy::Solid,
                    Some(false) => {}
                    None => unknown = true,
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

impl Motion {
    /// Returns only the locally accepted translation. UNKNOWN (unloaded chunks)
    /// blocks entry without becoming a surface on which the player can jump.
    pub(crate) fn advance(
        &mut self,
        mut feet: Vec3,
        delta: Vec3,
        dt: f32,
        jump: bool,
        check: impl Fn(Vec3, Vec3) -> Occupancy,
    ) -> Vec3 {
        let start = feet;
        self.horizontal_collision = false;
        if dt <= 0. {
            return Vec3::ZERO;
        }
        let start_status = occupancy(feet, &check);
        if start_status == Occupancy::Unknown {
            return Vec3::ZERO;
        }
        if start_status == Occupancy::Solid {
            // Recover only from a small spawn overlap, not by walking through
            // a wall or jumping into an unloaded volume.
            let (mut blocked, mut free) = (0., HALF);
            if occupancy(feet + Vec3::Y * free, &check) != Occupancy::Free {
                return Vec3::ZERO;
            }
            for _ in 0..10 {
                let rise = (blocked + free) * 0.5;
                match occupancy(feet + Vec3::Y * rise, &check) {
                    Occupancy::Free => free = rise,
                    Occupancy::Solid => blocked = rise,
                    Occupancy::Unknown => return Vec3::ZERO,
                }
            }
            feet.y += free;
            self.velocity = 0.;
        }
        let support = |p| occupancy(p - Vec3::Y * (EPS * 2.), &check);
        let standing = self.velocity <= 0. && support(feet) == Occupancy::Solid;
        self.grounded = standing;
        if jump && standing {
            self.velocity = JUMP_SPEED;
            self.grounded = false;
        }
        for axis in [Vec3::X * delta.x, Vec3::Z * delta.z] {
            if axis == Vec3::ZERO {
                continue;
            }
            let at = feet + axis;
            let block = occupancy(at, &check);
            if block == Occupancy::Free {
                feet = at;
            } else if self.grounded
                && block == Occupancy::Solid
                && occupancy(feet + Vec3::Y * HALF, &check) == Occupancy::Free
                && occupancy(at + Vec3::Y * HALF, &check) == Occupancy::Free
                && support(at + Vec3::Y * HALF) == Occupancy::Solid
            {
                feet = at + Vec3::Y * HALF;
            } else {
                self.horizontal_collision = true;
            }
        }
        if self.velocity <= 0. && support(feet) == Occupancy::Solid {
            self.velocity = 0.;
            self.grounded = true;
            return feet - start;
        }
        self.grounded = false;
        if self.velocity <= 0. && support(feet) == Occupancy::Unknown {
            self.velocity = 0.;
            return feet - start;
        }
        self.velocity = (self.velocity - GRAVITY * dt).max(-6.0);
        let rise = self.velocity * dt;
        // A maximum 40 ms frame and terminal speed stay below one half-cell.
        let at = feet + Vec3::Y * rise;
        if occupancy(at, &check) == Occupancy::Free {
            feet = at;
        } else {
            // Recover the exact floor/ceiling boundary to avoid hovering by a frame.
            let (mut safe, mut blocked) = (0., 1.);
            for _ in 0..10 {
                let fraction = (safe + blocked) * 0.5;
                if occupancy(feet + Vec3::Y * (rise * fraction), &check) == Occupancy::Free {
                    safe = fraction;
                } else {
                    blocked = fraction;
                }
            }
            feet.y += rise * safe;
            self.grounded = rise < 0. && support(feet) == Occupancy::Solid;
            self.velocity = 0.;
        }
        feet - start
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grid_advance(
        m: &mut Motion,
        p: Vec3,
        delta: Vec3,
        dt: f32,
        jump: bool,
        cell: impl Fn([i32; 3]) -> Option<bool>,
    ) -> Vec3 {
        m.advance(p, delta, dt, jump, |lo, hi| grid(lo, hi, &cell))
    }

    #[test]
    fn frees_a_saved_spawn_slightly_inside_a_real_surface() {
        let mut m = Motion::default();
        let delta = m.advance(
            Vec3::new(0., -0.035, 0.),
            Vec3::X * 0.04,
            0.030,
            false,
            |lo, _| {
                if lo.y < 0. {
                    Occupancy::Solid
                } else {
                    Occupancy::Free
                }
            },
        );
        assert!(
            delta.x > 0.035 && (0.03..0.04).contains(&delta.y),
            "{delta:?}"
        );
    }

    fn floor([_, y, _]: [i32; 3]) -> Option<bool> {
        Some(y < 0)
    }

    #[test]
    fn moves_on_a_floor_below_the_spawn_band_and_steps_down() {
        let cell = |[x, y, _]: [i32; 3]| Some(y < if x < 2 { -2 } else { -3 });
        let mut p = Vec3::new(0.0, -BLOCK, 0.0);
        let mut m = Motion::default();
        for _ in 0..32 {
            p += grid_advance(&mut m, p, Vec3::X * 0.03, 0.03, false, cell);
        }
        for _ in 0..15 {
            p += grid_advance(&mut m, p, Vec3::ZERO, 0.03, false, cell);
        }
        assert!(p.x > 0.9 && (p.y + 3. * HALF).abs() < 0.003, "{p:?}");
        assert!(m.grounded);
    }

    #[test]
    fn jumps_once_and_lands_without_passing_through_the_floor() {
        let mut p = Vec3::ZERO;
        let mut m = Motion::default();
        p += grid_advance(&mut m, p, Vec3::ZERO, 0.02, true, floor);
        assert!(p.y > 0. && !m.grounded);
        let mut max = p.y;
        for i in 0..85 {
            p += grid_advance(&mut m, p, Vec3::ZERO, 0.02, i == 8, floor);
            max = max.max(p.y);
        }
        assert!((0.55..0.80).contains(&max), "{max}");
        assert!(m.grounded && p.y.abs() < 0.003, "{p:?}");
    }

    #[test]
    fn unknown_chunk_stops_walking_but_does_not_count_as_floor() {
        let mut m = Motion::default();
        let delta = grid_advance(
            &mut m,
            Vec3::ZERO,
            Vec3::X * 0.20,
            0.03,
            false,
            |[x, y, _]| (x <= 0).then_some(y < 0),
        );
        assert_eq!(delta, Vec3::ZERO);
        assert!(m.horizontal_collision);
        let mut m = Motion::default();
        let delta = grid_advance(&mut m, Vec3::ZERO, Vec3::ZERO, 0.03, true, |[_, y, _]| {
            (y >= 0).then_some(false)
        });
        assert_eq!(delta, Vec3::ZERO);
        assert!(!m.grounded);
    }
}
