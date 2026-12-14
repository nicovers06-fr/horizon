//! Common coordinate transform from the XR/touch scene into server space.
use crate::world::{BLOCK, ORIGIN};
use glam::Vec3;
use std::ops::RangeInclusive;

const HALF_SPAN: [i32; 3] = [9, 7, 9];
const STRIDE: i32 = 4;
pub(super) const TILES: usize = 19 * 15 * 19;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Window(pub [i32; 3]);

impl Window {
    pub(super) fn for_position(local: [i32; 3]) -> Self {
        Self(local.map(|i| (i + STRIDE / 2).div_euclid(STRIDE) * STRIDE))
    }

    pub(super) fn track(self, local: [i32; 3]) -> Self {
        let mut next = Self::for_position(local);
        // Keep enough vertical margin to avoid rebuilding the whole mesh
        // at takeoff and landing near the stride boundary.
        if self.0[1].abs_diff(local[1]) < STRIDE as u32 {
            next.0[1] = self.0[1];
        }
        next
    }

    pub(super) fn ranges(self) -> [RangeInclusive<i32>; 3] {
        std::array::from_fn(|i| self.0[i] - HALF_SPAN[i]..=self.0[i] + HALF_SPAN[i])
    }

    pub(super) fn index(self, p: [i32; 3]) -> Option<usize> {
        let shifted: [i32; 3] = std::array::from_fn(|i| p[i] - self.0[i] + HALF_SPAN[i]);
        let [x, y, z] = shifted;
        ((0..19).contains(&x) && (0..15).contains(&y) && (0..19).contains(&z))
            .then(|| (y * 19 * 19 + z * 19 + x) as usize)
    }
}

pub(super) fn absolute_block(base: [i32; 3], cell: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| base[i] + cell[i])
}

pub(super) fn hit_point(base: [i32; 3], point: Vec3) -> [f64; 3] {
    let v = ((point - ORIGIN) / BLOCK).to_array();
    std::array::from_fn(|i| f64::from(base[i]) + f64::from(v[i]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_follows_all_axes_without_moving_the_world_origin() {
        let base = [120, 71, -250];
        for position in [[12, -9, 15], [-14, 8, -17]] {
            let window = Window::for_position(position);
            assert!(window.index(position).is_some());
            let [xs, ys, zs] = window.ranges();
            assert_eq!(
                window.index([*xs.start(), *ys.start(), *zs.start()]),
                Some(0)
            );
            assert_eq!(
                window.index([*xs.end(), *ys.end(), *zs.end()]),
                Some(TILES - 1)
            );
            assert!(
                window
                    .index([*xs.end() + 1, position[1], position[2]])
                    .is_none()
            );
            assert_eq!(
                absolute_block(base, position),
                std::array::from_fn(|i| base[i] + position[i])
            );
        }
    }

    #[test]
    fn jump_does_not_rebuild_the_vertical_window_at_a_stride_boundary() {
        for center in [-16, -4, 0, 4, 16] {
            let window = Window([0, center, 0]);
            for offset in [1, 2, 3, 2, 1, -1, -2, -3, -2, -1] {
                assert!(window.track([0, center + offset, 0]) == window);
                assert!(window.index([0, center + offset + 2, 0]).is_some());
            }
            assert!(window.track([0, center + 4, 0]) == Window([0, center + 4, 0]));
            assert!(window.track([0, center - 4, 0]) == Window([0, center - 4, 0]));
            assert!(window.track([2, center + 2, -3]) == Window([4, center, -4]));
        }
    }

    #[test]
    fn keeps_sub_block_cursor_at_negative_and_large_coordinates() {
        let base = [29_999_900, 64, -29_999_900];
        let block = absolute_block(base, [1, -1, -2]);
        let cursor = hit_point(base, ORIGIN + Vec3::new(1.25, 0., -1.25) * BLOCK);
        assert_eq!(block, [29_999_901, 63, -29_999_902]);
        for (i, expected) in [0.25, 1., 0.75].into_iter().enumerate() {
            assert!((cursor[i] - f64::from(block[i]) - expected).abs() < 1e-5);
        }
    }
}
