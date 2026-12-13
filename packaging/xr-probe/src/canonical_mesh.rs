//! Render the bounded solo window with the desktop's state model and sprite IDs.
//! The diagnostic scene and its synthetic atlas remain separate.
use crate::world::BLOCK;
use anyhow::{Context, Result};
use horizon_assets::{
    model::Direction,
    terrain_vertex::{OPAQUE_LAYER, TerrainVertex},
};
use horizon_core::position::BlockPos;
use horizon_game::RenderAssets;
use horizon_world::registry::BlockStateId;
use std::ops::RangeInclusive;

fn neighbor(p: [i32; 3], dir: Direction) -> [i32; 3] {
    let [x, y, z] = p;
    match dir {
        Direction::Down => [x, y - 1, z],
        Direction::Up => [x, y + 1, z],
        Direction::North => [x, y, z - 1],
        Direction::South => [x, y, z + 1],
        Direction::West => [x - 1, y, z],
        Direction::East => [x + 1, y, z],
    }
}

#[derive(Default)]
pub(crate) struct Mesh {
    pub(crate) solid: Vec<u8>,
    pub(crate) translucent: Vec<u8>,
}

pub(crate) fn mesh(
    assets: &RenderAssets,
    base: [i32; 3],
    [xs, ys, zs]: [RangeInclusive<i32>; 3],
    state: impl Fn([i32; 3]) -> Option<BlockStateId>,
) -> Result<Mesh> {
    let mut solid = Vec::new();
    let mut translucent = Vec::new();
    let mut models = Vec::new();
    let mut adjoining = Vec::new();
    let at = |p: [i32; 3]| {
        let [x, y, z] = std::array::from_fn(|i| base[i] + p[i]);
        BlockPos::new(x, y, z)
    };

    for y in ys {
        for z in zs.clone() {
            for x in xs.clone() {
                let p = [x, y, z];
                let Some(id) = state(p) else {
                    continue;
                };
                assets
                    .model_catalog
                    .models_at(id, at(p), &mut models)
                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                for model in &models {
                    for face in &model.faces {
                        if let Some(direction) = face.quad.cull {
                            let next = neighbor(p, direction);
                            if let Some(id) = state(next) {
                                assets
                                    .model_catalog
                                    .models_at(id, at(next), &mut adjoining)
                                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                                if adjoining.len() == 1
                                    && adjoining[0].cube.is_some()
                                    && !adjoining[0].faces.is_empty()
                                    && adjoining[0]
                                        .faces
                                        .iter()
                                        .all(|face| face.opaque && !face.translucent)
                                {
                                    continue;
                                }
                            }
                        }
                        let layer = u16::try_from(face.layer)?;
                        anyhow::ensure!(
                            face.layer < assets.texture_layers && layer < OPAQUE_LAYER,
                            "Horizon model references an invalid terrain sprite"
                        );
                        let layer = if face.opaque {
                            layer | OPAQUE_LAYER
                        } else {
                            layer
                        };
                        let shade = if !face.quad.shade {
                            255
                        } else {
                            match face
                                .quad
                                .shade_direction_override
                                .unwrap_or(face.quad.facing)
                            {
                                Direction::Down => 127,
                                Direction::Up => 255,
                                Direction::North | Direction::South => 204,
                                Direction::East | Direction::West => 153,
                            }
                        };
                        let mut rgb = [shade; 4];
                        rgb[3] = 255;
                        if let Some(color) = face.quad.color {
                            for (i, dst) in rgb[..3].iter_mut().enumerate() {
                                *dst = (u16::from(*dst)
                                    * (((color as u32 >> (16 - 8 * i)) & 255) as u16)
                                    / 255) as u8;
                            }
                        }
                        for corner in [0, 1, 2, 0, 2, 3] {
                            let pos = std::array::from_fn(|i| {
                                (p[i] as f32 + face.quad.positions[corner][i]) * BLOCK
                            });
                            let vertices = if face.translucent {
                                &mut translucent
                            } else {
                                &mut solid
                            };
                            vertices.push(TerrainVertex::packed_uv(
                                pos,
                                face.uv_fixed[corner],
                                layer,
                                u32::from_le_bytes(rgb),
                                240,
                            ));
                        }
                    }
                }
            }
        }
    }

    u32::try_from(solid.len()).context("Horizon solo solid mesh exceeds the draw limit")?;
    u32::try_from(translucent.len())
        .context("Horizon solo translucent mesh exceeds the draw limit")?;
    Ok(Mesh {
        solid: bytemuck::cast_slice(&solid).to_vec(),
        translucent: bytemuck::cast_slice(&translucent).to_vec(),
    })
}
