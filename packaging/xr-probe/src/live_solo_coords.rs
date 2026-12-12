//! Common coordinate transform from the XR/touch scene into server space.
use crate::world::{BLOCK, ORIGIN, X, Y, Z};
use glam::Vec3;

pub(super) fn local_index([x, y, z]: [i32; 3]) -> Option<usize> {
    (X.contains(&x) && Y.contains(&y) && Z.contains(&z)).then(|| {
        let w = X.clone().count();
        let d = Z.clone().count();
        (y - Y.start()) as usize * w * d + (z - Z.start()) as usize * w + (x - X.start()) as usize
    })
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
