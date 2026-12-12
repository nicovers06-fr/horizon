//! Shared layout and pointer capture for the Android flat view.
use glam::Vec2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    Place,
    Break,
    Terrain,
    Recenter,
}

pub(crate) struct Layout {
    pub(crate) size: Vec2,
    pub(crate) sticks: [Vec2; 2],
    pub(crate) buttons: [(Action, Vec2); 4],
    pub(crate) radius: f32,
}

impl Layout {
    pub(crate) fn new(w: u32, h: u32) -> Self {
        let size = Vec2::new(w as f32, h as f32);
        let unit = size.min_element();
        let stick = unit * 0.17;
        let y = size.y - unit * 0.21;
        let right = size.x - unit * 0.25;
        Self {
            size,
            sticks: [Vec2::new(unit * 0.25, y), Vec2::new(right, y)],
            buttons: [
                (
                    Action::Place,
                    Vec2::new(right - unit * 0.16, y - unit * 0.25),
                ),
                (
                    Action::Break,
                    Vec2::new(right + unit * 0.04, y - unit * 0.25),
                ),
                (Action::Terrain, Vec2::new(right, unit * 0.13)),
                (Action::Recenter, Vec2::new(unit * 0.25, unit * 0.13)),
            ],
            radius: stick,
        }
    }

    pub(crate) fn button_radius(&self) -> f32 {
        self.radius * 0.43
    }
}

#[derive(Default)]
pub(crate) struct Controls {
    pointers: [Option<i32>; 2],
    pub(crate) axes: [Vec2; 2],
    actions: [bool; 4],
}

impl Controls {
    pub(crate) fn down(&mut self, layout: &Layout, id: i32, pos: Vec2) {
        if let Some((i, _)) = layout
            .buttons
            .iter()
            .enumerate()
            .find(|(_, (_, at))| at.distance(pos) <= layout.button_radius() * 1.15)
        {
            self.actions[i] = true;
        } else if let Some(index) = (0..2).find(|&i| {
            self.pointers[i].is_none() && layout.sticks[i].distance(pos) <= layout.radius * 1.12
        }) {
            self.pointers[index] = Some(id);
            self.motion(layout, id, pos);
        }
    }

    pub(crate) fn motion(&mut self, layout: &Layout, id: i32, pos: Vec2) {
        if let Some(i) = self.pointers.iter().position(|&slot| slot == Some(id)) {
            let delta = ((pos - layout.sticks[i]) / layout.radius).clamp_length_max(1.);
            self.axes[i] = Vec2::new(delta.x, -delta.y);
        }
    }

    pub(crate) fn up(&mut self, id: i32) {
        if let Some(i) = self.pointers.iter().position(|&slot| slot == Some(id)) {
            self.pointers[i] = None;
            self.axes[i] = Vec2::ZERO;
        }
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn take_actions(&mut self) -> [bool; 4] {
        std::mem::take(&mut self.actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sticks_keep_their_own_finger_even_across_the_screen() {
        let l = Layout::new(1920, 1080);
        let mut c = Controls::default();
        c.down(&l, 7, l.sticks[0]);
        c.down(&l, 2, l.sticks[1]);
        c.motion(&l, 7, l.sticks[0] - Vec2::Y * l.radius);
        c.motion(&l, 2, l.sticks[1] + Vec2::X * l.radius * 2.);
        assert!(c.axes[0].abs_diff_eq(Vec2::Y, 1e-5));
        assert!(c.axes[1].abs_diff_eq(Vec2::X, 1e-5));
        c.up(7);
        assert_eq!(c.axes, [Vec2::ZERO, Vec2::X]);
        c.clear();
        assert_eq!(c.axes, [Vec2::ZERO; 2]);
    }

    #[test]
    fn a_thumb_can_release_look_then_edit_while_the_other_keeps_walking() {
        let l = Layout::new(2316, 904);
        let mut c = Controls::default();
        c.down(&l, 11, l.sticks[0]);
        c.down(&l, 4, l.sticks[1]);
        c.motion(&l, 11, l.sticks[0] - Vec2::Y * l.radius);
        c.motion(&l, 4, l.sticks[1] + Vec2::X * l.radius);
        c.up(4);
        for (i, expected) in [
            (1, [false, true, false, false]),
            (0, [true, false, false, false]),
        ] {
            c.down(&l, 4, l.buttons[i].1);
            c.up(4);
            assert!(c.axes[0].abs_diff_eq(Vec2::Y, 1e-5));
            assert_eq!(c.axes[1], Vec2::ZERO);
            assert_eq!(c.take_actions(), expected);
            assert_eq!(c.take_actions(), [false; 4]);
        }
    }

    #[test]
    fn hud_shader_validates() {
        let shader = naga::front::wgsl::parse_str(include_str!("flat_hud.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&shader)
        .unwrap();
    }

    #[test]
    fn buttons_remain_distinct_and_consume_a_press_at_most_once() {
        let l = Layout::new(1080, 800);
        let mut c = Controls::default();
        for (i, (action, pos)) in l.buttons.into_iter().enumerate() {
            assert_eq!(
                action,
                [
                    Action::Place,
                    Action::Break,
                    Action::Terrain,
                    Action::Recenter
                ][i]
            );
            c.down(&l, 4, pos);
            c.up(4);
            assert_eq!(c.take_actions(), std::array::from_fn(|j| i == j));
            assert_eq!(c.take_actions(), [false; 4]);
        }
        assert_eq!(l.size, Vec2::new(1080., 800.));
    }
}
