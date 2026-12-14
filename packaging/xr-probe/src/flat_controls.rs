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
        Self {
            size,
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

    pub(crate) fn jump_icon(&self) -> Vec2 {
        let unit = self.size.min_element();
        self.buttons[1].1 - Vec2::Y * unit * 0.20
    }

    pub(crate) fn inventory_icon(&self) -> Vec2 {
        Vec2::new(self.size.x * 0.5, self.size.min_element() * 0.13)
    }

    pub(crate) fn pause_icon(&self) -> Vec2 {
        let unit = self.size.min_element();
        Vec2::new(self.size.x - unit * 0.085, unit * 0.13)
    }

    pub(crate) fn pause_hit(&self, point: Vec2, paused: bool) -> bool {
        if paused {
            let (origin, scale) = self.panel();
            let delta = ((point - origin) / scale - crate::pause_panel::CENTER).abs();
            delta.cmple(crate::pause_panel::SIZE * 0.5).all()
        } else {
            point.distance(self.pause_icon()) <= self.button_radius() * 1.05
        }
    }

    pub(crate) fn hotbar(&self) -> (Vec2, f32) {
        let unit = self.size.min_element();
        let left = unit * 0.035;
        let size = (self.buttons[0].1.x - self.button_radius() * 1.3 - left).min(unit * 0.80) / 9.;
        (Vec2::new(left, self.buttons[0].1.y - size * 0.5), size)
    }

    pub(crate) fn panel(&self) -> (Vec2, f32) {
        use crate::inventory::{PANEL_ORIGIN, SIZE};
        let scale = (self.size.x * 0.90 / SIZE.x).min(self.size.y * 0.93 / SIZE.y);
        (
            (self.size - SIZE * scale) * 0.5 - PANEL_ORIGIN * scale,
            scale,
        )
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
    jump: bool,
    break_contact: Option<i32>,
}

impl Controls {
    pub(crate) fn take_jump_press(&mut self) -> bool {
        std::mem::take(&mut self.jump)
    }

    pub(crate) fn jump_press_at(&mut self, layout: &Layout, pos: Vec2, live: bool) -> bool {
        if live && layout.jump_icon().distance(pos) <= layout.button_radius() * 1.15 {
            self.jump = true;
            return true;
        }
        false
    }

    pub(crate) fn down(&mut self, layout: &Layout, id: i32, pos: Vec2) {
        if let Some((i, (action, _))) = layout
            .buttons
            .iter()
            .enumerate()
            .find(|(_, (_, at))| at.distance(pos) <= layout.button_radius() * 1.15)
        {
            self.actions[i] = true;
            if *action == Action::Break && self.break_contact.is_none() {
                self.break_contact = Some(id);
            }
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

    pub(crate) fn break_held(&self) -> bool {
        self.break_contact.is_some()
    }

    pub(crate) fn up(&mut self, id: i32) {
        if self.break_contact == Some(id) {
            self.break_contact = None;
        }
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

    pub(crate) fn take_actions(&mut self) -> [bool; 4] {
        std::mem::take(&mut self.actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_minus_survives_consuming_the_edge_and_stops_on_release() {
        let l = Layout::new(1920, 1080, 320);
        let mut c = Controls::default();
        c.down(&l, 7, l.buttons[1].1);
        assert!(c.take_actions()[1] && c.break_held());
        c.up(8);
        assert!(c.break_held());
        c.up(7);
        assert!(!c.break_held());
    }

    #[test]
    fn solo_jump_target_is_distinct_and_edge_triggered() {
        for (w, h) in [(720, 1280), (1920, 1080), (1024, 1024)] {
            let l = Layout::new(w, h, 320);
            let mut c = Controls::default();
            let at = l.jump_icon();
            assert!(
                l.buttons
                    .iter()
                    .all(|(_, p)| p.distance(at) > l.button_radius() * 2.3)
            );
            assert!(!c.jump_press_at(&l, at, false));
            assert!(c.jump_press_at(&l, at, true));
            assert!(c.take_jump_press());
            assert!(!c.take_jump_press());
            assert_eq!(c.axes, [Vec2::ZERO; 2]);
        }
    }

    #[test]
    fn pause_hit_target_is_separate_and_resume_card_captures_its_center() {
        let layout = Layout::new(1920, 1080, 320);
        assert!(layout.pause_hit(layout.pause_icon(), false));
        assert!(!layout.pause_hit(layout.pause_icon(), true));
        assert!(layout.pause_hit(layout.size * 0.5, true));
        assert!(!layout.pause_hit(layout.size * 0.5, false));
        assert!(!layout.pause_hit(layout.inventory_icon(), false));
        assert!(
            layout
                .buttons
                .iter()
                .all(|(_, p)| p.distance(layout.pause_icon()) > layout.button_radius() * 2.2)
        );
    }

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
    fn nine_hotbar_slots_and_inventory_icon_fit_without_covering_world_actions() {
        for (w, h) in [(2400, 1080), (1920, 1440), (1080, 1920)] {
            let layout = Layout::new(w, h, 320);
            let (origin, side) = layout.hotbar();
            assert!(side > 0.);
            let hit = layout.button_radius() * 1.15;
            assert!(origin.x + 9. * side + hit < layout.buttons[0].1.x);
            assert!(origin.y + side < layout.size.y);
            assert!(
                layout
                    .buttons
                    .iter()
                    .all(|(_, p)| p.distance(layout.inventory_icon()) > 2. * hit)
            );
            let (origin, scale) = layout.panel();
            let origin = origin + crate::inventory::PANEL_ORIGIN * scale;
            assert!(origin.min_element() > 0.);
            assert!(
                (origin + crate::inventory::SIZE * scale)
                    .cmplt(layout.size)
                    .all()
            );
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
