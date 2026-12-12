//! Standalone first recipe. The full desktop recipe pack isn't bundled here.
use crate::build_palette::Block;

pub(crate) const INPUT: usize = 100;
pub(crate) const RESULT: usize = 200;
pub(crate) const CAPACITY: u8 = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stack {
    pub(crate) block: Block,
    pub(crate) count: u8,
}

impl Stack {
    pub(crate) const fn one(block: Block) -> Self {
        Self { block, count: 1 }
    }
}

/// Shapeless oak planks: one occupied cell with an oak log. A stack of logs
/// in that cell can produce multiple crafts, one log per result pickup.
pub(crate) fn oak_planks(grid: &[Option<Stack>; 4]) -> Option<(usize, Stack)> {
    let mut occupied = grid
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.map(|s| (i, s)));
    let (slot, input) = occupied.next()?;
    (input.block == Block::OakLog && occupied.next().is_none()).then_some((
        slot,
        Stack {
            block: Block::OakPlanks,
            count: 4,
        },
    ))
}
