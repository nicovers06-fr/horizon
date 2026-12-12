//! Shared block selection for the creative playtest, not a survival inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Block {
    #[default]
    Stone,
    Dirt,
    Grass,
}

impl Block {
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
