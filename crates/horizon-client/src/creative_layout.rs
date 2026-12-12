//! Shared logical coordinates of the desktop creative item picker.
pub const WIDTH: f32 = 195.0;
pub const HEIGHT: f32 = 136.0;
pub const DISPLAY: usize = 900;

pub fn tab_slot_position(slot: usize) -> Option<(f32, f32)> {
    match slot {
        0..9 => Some((9.0 + slot as f32 * 18.0, 112.0)),
        _ if (DISPLAY..DISPLAY + 45).contains(&slot) => {
            let i = slot - DISPLAY;
            Some((9.0 + (i % 9) as f32 * 18.0, 18.0 + (i / 9) as f32 * 18.0))
        }
        _ => None,
    }
}
