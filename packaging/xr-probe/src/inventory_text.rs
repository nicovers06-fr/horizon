//! Compact diagnostic bitmap glyphs shared by the phone and wrist keyboard.
use glam::Vec2;

const LETTERS: [[u8; 5]; 26] = [
    [2, 5, 7, 5, 5],
    [6, 5, 6, 5, 6],
    [3, 4, 4, 4, 3],
    [6, 5, 5, 5, 6],
    [7, 4, 6, 4, 7],
    [7, 4, 6, 4, 4],
    [3, 4, 5, 5, 3],
    [5, 5, 7, 5, 5],
    [7, 2, 2, 2, 7],
    [1, 1, 1, 5, 2],
    [5, 5, 6, 5, 5],
    [4, 4, 4, 4, 7],
    [5, 7, 7, 5, 5],
    [5, 7, 7, 7, 5],
    [2, 5, 5, 5, 2],
    [6, 5, 6, 4, 4],
    [2, 5, 5, 7, 3],
    [6, 5, 6, 5, 5],
    [3, 4, 2, 1, 6],
    [7, 2, 2, 2, 2],
    [5, 5, 5, 5, 7],
    [5, 5, 5, 5, 2],
    [5, 5, 7, 7, 5],
    [5, 5, 2, 5, 5],
    [5, 5, 2, 2, 2],
    [7, 1, 2, 4, 7],
];

const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 3, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];
pub(crate) fn draw(
    value: &str,
    at: Vec2,
    px: f32,
    ink: [f32; 4],
    emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
) {
    for (i, c) in value.bytes().enumerate() {
        let c = c.to_ascii_uppercase();
        let data = match c {
            b'A'..=b'Z' => LETTERS[(c - b'A') as usize],
            b'0'..=b'9' => DIGITS[(c - b'0') as usize],
            b'<' => [1, 2, 4, 2, 1],
            b'>' => [4, 2, 1, 2, 4],
            b'_' => [0, 0, 0, 0, 7],
            _ => continue,
        };
        for (row, bits) in data.into_iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) != 0 {
                    emit(
                        at + Vec2::new((i * 4 + col) as f32, row as f32) * px,
                        Vec2::splat(px),
                        ink,
                    );
                }
            }
        }
    }
}
