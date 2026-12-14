//! Shared pause card; positions are centered in the existing inventory plane.
use crate::frame_stats::Summary;
use glam::Vec2;

pub(crate) const SIZE: Vec2 = Vec2::new(145., 66.);
pub(crate) const CENTER: Vec2 = Vec2::new(
    crate::inventory::PANEL_ORIGIN.x + crate::inventory::SIZE.x * 0.5,
    crate::inventory::PANEL_ORIGIN.y + crate::inventory::SIZE.y * 0.5,
);
const BG: [f32; 4] = [0.055, 0.08, 0.13, 1.];

pub(crate) fn paint(
    resume: &str,
    summary: Option<Summary>,
    emit: &mut impl FnMut(Vec2, Vec2, [f32; 4]),
) {
    let at = CENTER - SIZE * 0.5;
    emit(at, SIZE, [0.32, 0.45, 0.55, 1.]);
    emit(at + Vec2::splat(1.), SIZE - Vec2::splat(2.), BG);
    let text = |label: &str, y: f32, scale, ink, emit: &mut _| {
        let width = (label.len() as f32 * 4. - 1.) * scale;
        crate::inventory_text::draw(
            label,
            Vec2::new(CENTER.x - width * 0.5, at.y + y),
            scale,
            ink,
            emit,
        );
    };
    text("PAUSE", 9., 2.4, [1., 0.90, 0.54, 1.], emit);
    let stats = summary.map_or_else(
        || "PAS ASSEZ DE MESURES".to_owned(),
        |s| format!("FPS {}  P95 {} MS", s.fps, s.p95_ms),
    );
    text(&stats, 32., 1.45, [0.64, 0.87, 1., 1.], emit);
    text(resume, 52., 1.4, [0.87, 0.94, 1., 1.], emit);
}
