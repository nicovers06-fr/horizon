//! Shared block selection for the creative playtest, not a survival inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Block {
    #[default]
    Stone,
    Dirt,
    Grass,
    OakLog,
    OakPlanks,
}

impl Block {
    pub(crate) fn material(self, clicked: [i32; 3], placed: [i32; 3]) -> u16 {
        use crate::preview_registry::{LOG_X, LOG_Y, LOG_Z, OAK_PLANKS};
        match self {
            Self::Stone => 3,
            Self::Dirt => 2,
            Self::Grass => 0,
            Self::OakLog if clicked[0] != placed[0] => LOG_X,
            Self::OakLog if clicked[2] != placed[2] => LOG_Z,
            Self::OakLog => LOG_Y,
            Self::OakPlanks => OAK_PLANKS,
        }
    }

    pub(crate) const fn color(self) -> [f32; 4] {
        match self {
            Self::Stone => [0.73, 0.77, 0.83, 1.],
            Self::Dirt => [0.73, 0.46, 0.23, 1.],
            Self::Grass => [0.35, 0.90, 0.41, 1.],
            Self::OakLog => [0.76, 0.52, 0.28, 1.],
            Self::OakPlanks => [0.86, 0.69, 0.45, 1.],
        }
    }
}
