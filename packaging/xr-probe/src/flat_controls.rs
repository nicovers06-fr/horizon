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
    pub(crate) buttons: [(Action, Vec2); 4],
    pub(crate) palette: [Vec2; 3],
    pub(crate) radius: f32,
    pub(crate) thumb: f32,
    pub(crate) travel: f32,
    deadzone: f32,
}

impl Layout {
    pub(crate) fn new(w: u32, h: u32, dpi: u32) -> Self {
        let size = Vec2::new(w as f32, h as f32);
        let unit = size.min_element();
        let scale = (dpi.max(1) as f32 / 160.).min(unit / 160.);
        // Keep the full circle and its enlarged hit target above the bottom
        // edge, leaving space for the system gesture area.
        let edit_y = size.y - unit * 0.115;
        let right = size.x - unit * 0.25;
        let palette_y = if size.x < size.y * 1.15 {
            edit_y - unit * 0.2
        } else {
            edit_y
        };
        Self {
            size,
            palette: std::array::from_fn(|slot| {
                Vec2::new(unit * (0.15 + slot as f32 * 0.20), palette_y)
            }),

            buttons: [
                (Action::Place, Vec2::new(right - unit * 0.16, edit_y)),
                (Action::Break, Vec2::new(right + unit * 0.04, edit_y)),
                (Action::Terrain, Vec2::new(right, unit * 0.13)),
                (Action::Recenter, Vec2::new(unit * 0.25, unit * 0.13)),
            ],
            radius: 60. * scale,
            thumb: 22. * scale,
            travel: 36. * scale,
            deadzone: 4. * scale,
        }
    }

    pub(crate) fn button_radius(&self) -> f32 {
        self.size.min_element() * 0.17 * 0.43
    }
}

#[derive(Clone, Copy)]
struct Contact {
    id: i32,
    origin: Vec2,
    offset: Vec2,
    visible: bool,
}

#[derive(Default)]
pub(crate) struct Controls {
    contacts: [Option<Contact>; 2],
    pub(crate) axes: [Vec2; 2],
    actions: [bool; 4],
    pending_slot: Option<usize>,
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
        } else if let Some(slot) = layout
            .palette
            .iter()
            .position(|at| at.distance(pos) <= layout.button_radius() * 1.15)
        {
            self.pending_slot = Some(slot);
        } else {
            let i = usize::from(pos.x >= layout.size.x * 0.5);
            if self.contacts[i].is_none() {
                self.contacts[i] = Some(Contact {
                    id,
                    origin: pos,
                    offset: Vec2::ZERO,
                    visible: false,
                });
            }
        }
    }

    pub(crate) fn motion(&mut self, layout: &Layout, id: i32, pos: Vec2) {
        let Some((i, contact)) = self
            .contacts
            .iter_mut()
            .enumerate()
            .find_map(|(i, slot)| slot.as_mut().filter(|c| c.id == id).map(|c| (i, c)))
        else {
            return;
        };
        let delta = pos - contact.origin;
        let strength =
            ((delta.length() - layout.deadzone) / (layout.travel - layout.deadzone)).clamp(0., 1.);
        contact.visible |= strength > 0.;
        contact.offset = delta.clamp_length_max(layout.travel);
        let unit = delta.try_normalize().unwrap_or(Vec2::ZERO);
        self.axes[i] = Vec2::new(unit.x, -unit.y) * strength;
    }

    pub(crate) fn up(&mut self, id: i32) {
        if let Some(i) = self
            .contacts
            .iter()
            .position(|slot| slot.is_some_and(|c| c.id == id))
        {
            self.contacts[i] = None;
            self.axes[i] = Vec2::ZERO;
        }
    }

    pub(crate) fn visible_sticks(&self) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        self.contacts
            .iter()
            .flatten()
            .filter(|c| c.visible)
            .map(|c| (c.origin, c.offset))
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn take_slot(&mut self) -> Option<usize> {
        self.pending_slot.take()
    }

    pub(crate) fn take_actions(&mut self) -> [bool; 4] {
        std::mem::take(&mut self.actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_is_invisible_and_drag_appears_at_the_initial_contact() {
        let l = Layout::new(1920, 1080, 320);
        let mut c = Controls::default();
        assert_eq!((l.radius, l.thumb, l.travel), (120., 44., 72.));
        let origin = Vec2::new(310., 447.);
        c.down(&l, 7, origin);
        assert!(c.visible_sticks().next().is_none());
        c.motion(&l, 7, origin + Vec2::new(4., -4.));
        assert!(c.visible_sticks().next().is_none());
        assert_eq!(c.axes, [Vec2::ZERO; 2]);
        c.motion(&l, 7, origin - Vec2::Y * 40.);
        assert_eq!(c.visible_sticks().next(), Some((origin, Vec2::NEG_Y * 40.)));
        assert_eq!(c.axes[0], Vec2::Y * 0.5);
        c.motion(&l, 7, origin);
        assert_eq!(c.visible_sticks().next(), Some((origin, Vec2::ZERO)));
        c.up(7);
        assert!(c.visible_sticks().next().is_none());
        assert_eq!(c.axes, [Vec2::ZERO; 2]);
    }

    #[test]
    fn each_finger_keeps_its_side_across_the_middle_and_the_thumb_is_capped() {
        let l = Layout::new(1920, 1080, 160);
        let mut c = Controls::default();
        let left = Vec2::new(250., 710.);
        let right = Vec2::new(1450., 710.);
        c.down(&l, 7, left);
        c.down(&l, 2, right);
        c.motion(&l, 7, right);
        c.motion(&l, 2, left);
        assert_eq!(c.axes, [Vec2::X, Vec2::NEG_X]);
        let offsets: Vec<_> = c.visible_sticks().collect();
        assert_eq!(offsets.len(), 2);
        assert_eq!((offsets[0].0, offsets[1].0), (left, right));
        assert!(offsets[0].1.abs_diff_eq(Vec2::X * 36., 1e-5));
        assert!(offsets[1].1.abs_diff_eq(Vec2::NEG_X * 36., 1e-5));
        c.up(7);
        assert_eq!(c.axes, [Vec2::ZERO, Vec2::NEG_X]);
        c.clear();
        assert_eq!(c.axes, [Vec2::ZERO; 2]);
        assert!(c.visible_sticks().next().is_none());
    }

    #[test]
    fn a_thumb_can_release_look_then_edit_while_the_other_keeps_walking() {
        let l = Layout::new(2316, 904, 160);
        let mut c = Controls::default();
        let left = Vec2::new(200., 750.);
        let right = Vec2::new(2000., 620.);
        c.down(&l, 11, left);
        c.down(&l, 4, right);
        c.motion(&l, 11, left - Vec2::Y * l.travel);
        c.motion(&l, 4, right + Vec2::X * l.travel);
        c.up(4);
        for (i, expected) in [
            (1, [false, true, false, false]),
            (0, [true, false, false, false]),
        ] {
            c.down(&l, 4, l.buttons[i].1);
            c.up(4);
            assert!(c.axes[0].abs_diff_eq(Vec2::Y, 1e-5));
            assert_eq!(c.axes[1], Vec2::ZERO);
            assert_eq!(c.visible_sticks().count(), 1);
            assert_eq!(c.take_actions(), expected);
            assert_eq!(c.take_actions(), [false; 4]);
        }
    }

    #[test]
    fn block_slots_do_not_overlap_actions_or_start_a_joystick() {
        for (w, h) in [(2400, 1080), (1920, 1440), (1080, 1920)] {
            let layout = Layout::new(w, h, 320);
            let mut input = Controls::default();
            let hit = layout.button_radius() * 1.15;
            for (slot, &point) in layout.palette.iter().enumerate() {
                assert!(
                    layout
                        .buttons
                        .iter()
                        .all(|(_, action)| point.distance(*action) > 2. * hit)
                );
                assert!(
                    layout
                        .palette
                        .iter()
                        .enumerate()
                        .all(|(other, center)| slot == other || point.distance(*center) > 2. * hit)
                );
                input.down(&layout, 1, point);
                input.motion(&layout, 1, point + Vec2::X * 100.);
                assert_eq!(input.take_slot(), Some(slot));
                assert_eq!(input.take_slot(), None);
                assert_eq!(input.take_actions(), [false; 4]);
                assert_eq!(input.axes, [Vec2::ZERO; 2]);
            }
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
    fn edit_buttons_sit_below_the_play_area_and_stay_inside_the_screen() {
        for (w, h) in [(2400, 1080), (2316, 904), (1920, 1440)] {
            let layout = Layout::new(w, h, 320);
            let [
                (Action::Place, plus),
                (Action::Break, minus),
                (_, terrain),
                (_, home),
            ] = layout.buttons
            else {
                panic!("button order changed")
            };
            let hit = layout.button_radius() * 1.15;
            assert_eq!(plus.y, minus.y);
            assert!(plus.y - hit >= layout.size.y * 0.79);
            assert!(minus.y + hit < layout.size.y);
            assert!(plus.x < minus.x && plus.distance(minus) > 2. * hit);
            assert!(minus.x + hit < layout.size.x && plus.x > layout.size.x * 0.5);
            assert!(terrain.y < layout.size.y * 0.2 && home.y < layout.size.y * 0.2);
        }
    }

    #[test]
    fn buttons_remain_distinct_and_consume_a_press_at_most_once() {
        let l = Layout::new(1080, 800, 160);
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
