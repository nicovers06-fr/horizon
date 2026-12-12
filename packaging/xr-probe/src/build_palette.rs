//! Shared block selection for the creative playtest, not a survival inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Block {
    #[default]
    Stone,
    Dirt,
    Grass,
    OakLog,
    OakPlanks,
    CraftingTable,
    OakSlab,
    StoneSlab,
}

impl Block {
    pub(crate) fn material(self, axis: usize, face_sign: i32) -> u16 {
        use crate::preview_registry::{CRAFTING_TABLE, LOG_X, LOG_Y, LOG_Z, OAK_PLANKS};
        match self {
            Self::Stone => 3,
            Self::Dirt => 2,
            Self::Grass => 0,
            Self::OakLog if axis == 0 => LOG_X,
            Self::OakLog if axis == 2 => LOG_Z,
            Self::OakLog => LOG_Y,
            Self::OakPlanks => OAK_PLANKS,
            Self::CraftingTable => CRAFTING_TABLE,
            Self::OakSlab if axis == 1 && face_sign < 0 => crate::preview_shapes::OAK_SLAB_TOP,
            Self::OakSlab => crate::preview_shapes::OAK_SLAB_BOTTOM,
            Self::StoneSlab if axis == 1 && face_sign < 0 => crate::preview_shapes::SLAB_TOP,
            Self::StoneSlab => crate::preview_shapes::SLAB_BOTTOM,
        }
    }

    pub(crate) const fn color(self) -> [f32; 4] {
        match self {
            Self::Stone | Self::StoneSlab => [0.73, 0.77, 0.83, 1.],
            Self::Dirt => [0.73, 0.46, 0.23, 1.],
            Self::Grass => [0.35, 0.90, 0.41, 1.],
            Self::OakLog => [0.76, 0.52, 0.28, 1.],
            Self::OakPlanks => [0.86, 0.69, 0.45, 1.],
            Self::CraftingTable => [0.74, 0.51, 0.25, 1.],
            Self::OakSlab => [0.86, 0.69, 0.45, 1.],
        }
    }
}
