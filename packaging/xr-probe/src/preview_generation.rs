//! Low-cost deterministic extension of the original walkable demo.
//! Not the game's full world generator; imported maps never use this path.
use crate::preview_shapes::SLAB_BOTTOM;

fn hash(x: i32, z: i32) -> u32 {
    let v =
        (x as u32).wrapping_mul(0x9e37_79b9) ^ (z as u32).wrapping_mul(0x85eb_ca6b) ^ 0x7b12_ef77;
    let v = (v ^ (v >> 16)).wrapping_mul(0x7feb_352d);
    let v = (v ^ (v >> 15)).wrapping_mul(0x846c_a68b);
    v ^ (v >> 16)
}

pub(crate) fn surface(x: i32, z: i32) -> i32 {
    const CELL: i32 = 24;
    let [gx, gz] = [x.div_euclid(CELL), z.div_euclid(CELL)];
    let [u, v] = [x.rem_euclid(CELL), z.rem_euclid(CELL)];
    let heights = [(gx, gz), (gx + 1, gz), (gx, gz + 1), (gx + 1, gz + 1)]
        .map(|(x, z)| (hash(x, z) % 5) as i32);
    let w = [
        (CELL - u) * (CELL - v),
        u * (CELL - v),
        (CELL - u) * v,
        u * v,
    ];
    let blended = heights
        .into_iter()
        .zip(w)
        .map(|(h, weight)| h * weight)
        .sum::<i32>();
    let height = (blended + CELL * CELL / 2) / (CELL * CELL);
    // Match the flat border of the hand-built sample, then introduce up to
    // four half steps gradually. Evaluate in global coordinates at every seam.
    let away_x = (-32 - x).max(x - 47).max(0);
    let away_z = (-96 - z).max(z - 15).max(0);
    height.min(away_x.max(away_z) / 4)
}

pub(crate) fn material(x: i32, y: i32, z: i32, half: i32) -> Option<u16> {
    let full = half / 2;
    if y < full {
        // Dirt below the grass cap; occasionally make exposed grass into a path.
        let top = y == full - 1 && half % 2 == 0;
        return Some(if top {
            if hash(x.div_euclid(5), z.div_euclid(5)).is_multiple_of(11) {
                2
            } else {
                0
            }
        } else {
            2
        });
    }
    if y == full && half % 2 == 1 {
        return Some(SLAB_BOTTOM);
    }
    // A few squat stone landmarks, all away from the straight routes
    // through spawn and never in the first few cells at an old edge.
    let old_x = (-35..=50).contains(&x);
    let old_z = (-99..=18).contains(&z);
    if half % 2 == 0
        && y == full
        && !(old_x && old_z)
        && x.abs() > 2
        && z.abs() > 2
        && x.rem_euclid(7) == 1
        && z.rem_euclid(7) == 2
        && hash(x, z).is_multiple_of(3)
    {
        return Some(3);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relief_remains_walkable_across_signed_tile_seams() {
        let mut heights = [false; 5];
        for x in -135..=100 {
            for z in -135..=100 {
                let h = surface(x, z);
                assert!((h - surface(x + 1, z)).abs() <= 1);
                assert!((h - surface(x, z + 1)).abs() <= 1);
                heights[h as usize] = true;
            }
        }
        assert!(heights.iter().filter(|&&used| used).count() >= 4);
        for at in [[-33, 0], [48, 0], [0, -97], [0, 16]] {
            let [x, z] = at;
            assert_eq!(surface(x, z), 0);
            assert!(material(x, -1, z, 0).is_some());
            assert!(material(x, 0, z, 0).is_none());
        }
    }
}
