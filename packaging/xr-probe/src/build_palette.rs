//! Shared block selection for the creative playtest, not a survival inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Block {
    #[default]
    Stone,
    Dirt,
    Grass,
}

impl Block {
    pub(crate) const ALL: [Self; 3] = [Self::Stone, Self::Dirt, Self::Grass];

    pub(crate) const fn material(self) -> u16 {
        match self {
            Self::Stone => 3,
            Self::Dirt => 2,
            Self::Grass => 0,
        }
    }

    pub(crate) const fn color(self) -> [f32; 4] {
        match self {
            Self::Stone => [0.73, 0.77, 0.83, 1.],
            Self::Dirt => [0.73, 0.46, 0.23, 1.],
            Self::Grass => [0.35, 0.90, 0.41, 1.],
        }
    }
}

#[derive(Default)]
pub(crate) struct Palette {
    slot: usize,
    cycle_armed: bool,
}

impl Palette {
    pub(crate) fn selected(&self) -> Block {
        Block::ALL[self.slot]
    }

    #[cfg(any(target_os = "android", test))]
    pub(crate) fn select(&mut self, slot: usize) {
        if slot < Block::ALL.len() {
            self.slot = slot;
        }
    }

    /// Holding A, losing focus, or reconnecting with A held never cycles again.
    pub(crate) fn cycle(&mut self, button: Option<bool>) {
        match button {
            None => self.cycle_armed = false,
            Some(false) => self.cycle_armed = true,
            Some(true) if std::mem::take(&mut self.cycle_armed) => {
                self.slot = (self.slot + 1) % Block::ALL.len();
            }
            Some(true) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn touch_and_vr_share_order_and_hold_does_not_repeat() {
        let mut p = Palette::default();
        p.cycle(Some(true));
        assert_eq!(p.selected(), Block::Stone);
        p.cycle(Some(false));
        p.cycle(Some(true));
        p.cycle(Some(true));
        assert_eq!(p.selected(), Block::Dirt);
        p.cycle(None);
        p.cycle(Some(true));
        assert_eq!(p.selected(), Block::Dirt);
        p.select(2);
        assert_eq!(p.selected(), Block::Grass);
        p.cycle(Some(false));
        p.cycle(Some(true));
        assert_eq!(p.selected(), Block::Stone);
    }
}
