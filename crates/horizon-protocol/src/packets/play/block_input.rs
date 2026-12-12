//! Shared input encoding for desktop and alternate clients. The clicked
//! position is not the eventual placement position: the server resolves that.
use super::{PlayerAction, Serverbound, UseItemOn};

/// Vanilla Direction.get3DDataValue(), using up for a missing face as the
/// desktop client does for a hit without a face normal.
pub fn face_direction(face: [i32; 3]) -> u8 {
    match face {
        [0, -1, 0] => 0,
        [0, 1, 0] => 1,
        [0, 0, -1] => 2,
        [0, 0, 1] => 3,
        [-1, 0, 0] => 4,
        [1, 0, 0] => 5,
        _ => 1,
    }
}

/// Main-/off-hand use against a hit in world coordinates.
pub fn use_on(
    hand: i32,
    pos: [i32; 3],
    face: [i32; 3],
    point: [f64; 3],
    inside: bool,
    sequence: i32,
) -> Serverbound {
    let cursor = std::array::from_fn(|i| (point[i] - f64::from(pos[i])) as f32);
    Serverbound::UseItemOn(UseItemOn {
        hand,
        pos,
        face: i32::from(face_direction(face)),
        cursor,
        inside,
        world_border: false,
        sequence,
    })
}

/// START_DESTROY_BLOCK. The server applies the active game mode and blocks
/// outside reach are not guaranteed to change.
pub fn start_destroy(pos: [i32; 3], direction: u8, sequence: i32) -> Serverbound {
    Serverbound::PlayerAction(PlayerAction {
        action: 0,
        pos,
        direction,
        sequence,
    })
}
