//! Standalone sample recipes. The full desktop recipe pack isn't bundled here.
use crate::build_palette::Block;

pub(crate) const INPUT: usize = 100;
pub(crate) const BENCH_INPUT: usize = 110;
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
pub(crate) fn oak_planks(grid: &[Option<Stack>]) -> Option<(usize, Stack)> {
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

/// Match the 2×2 square at any valid offset in the personal or table grid.
pub(crate) fn workbench(grid: &[Option<Stack>], width: usize) -> Option<([usize; 4], Stack)> {
    if grid.iter().flatten().count() != 4 {
        return None;
    }
    for y in 0..width - 1 {
        for x in 0..width - 1 {
            let at = y * width + x;
            let cells = [at, at + 1, at + width, at + width + 1];
            if cells
                .iter()
                .all(|&i| grid[i].is_some_and(|s| s.block == Block::OakPlanks))
            {
                return Some((cells, Stack::one(Block::CraftingTable)));
            }
        }
    }
    None
}

/// Three matching planks or stone blocks in any one horizontal row of the workbench, no extras.
pub(crate) fn slabs(grid: &[Option<Stack>], width: usize) -> Option<([usize; 3], Stack)> {
    if width != 3 || grid.iter().flatten().count() != 3 {
        return None;
    }
    for (row, cells) in grid.chunks_exact(3).enumerate() {
        let output = match cells[0].map(|s| s.block) {
            Some(Block::OakPlanks) => Block::OakSlab,
            Some(Block::Stone) => Block::StoneSlab,
            _ => continue,
        };
        if cells
            .iter()
            .all(|s| s.map(|s| s.block) == cells[0].map(|s| s.block))
        {
            let at = row * 3;
            return Some((
                [at, at + 1, at + 2],
                Stack {
                    block: output,
                    count: 6,
                },
            ));
        }
    }
    None
}
