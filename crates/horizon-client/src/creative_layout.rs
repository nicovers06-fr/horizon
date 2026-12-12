//! Shared logical coordinates of the desktop creative item picker.
pub const WIDTH: f32 = 195.0;
pub const HEIGHT: f32 = 136.0;
pub const TAB_ROW_DEPTH: f32 = 28.0;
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

pub fn tab_position(column: u32, top: bool) -> (f32, f32) {
    let x = if column >= 5 {
        WIDTH - 27.0 * (7 - column) as f32 + 1.0
    } else {
        column as f32 * 27.0
    };
    (x, if top { -TAB_ROW_DEPTH } else { HEIGHT - 4.0 })
}

pub fn inventory_slot_position(slot: usize) -> Option<(f32, f32)> {
    match slot {
        0..9 => Some((9.0 + slot as f32 * 18.0, 112.0)),
        9..36 => Some((
            9.0 + ((slot - 9) % 9) as f32 * 18.0,
            54.0 + ((slot - 9) / 9) as f32 * 18.0,
        )),
        500..504 => {
            let position = slot - 500;
            Some((
                54.0 + (position / 2) as f32 * 54.0,
                6.0 + (position % 2) as f32 * 27.0,
            ))
        }
        504 => Some((35.0, 20.0)),
        _ => None,
    }
}
