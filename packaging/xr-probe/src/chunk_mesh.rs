//! An XR consumer of Horizon's asset baker and terrain vertex ABI.
//! The resident arena remains small; static opaque cubes need no mod materials.
use std::{collections::BTreeMap, sync::OnceLock};

use horizon_assets::{
    bake::{ModelQuad, bake_flat_face, default_uv},
    model::{Direction, Material},
    terrain_vertex::{OPAQUE_LAYER, TerrainVertex},
};
use horizon_core::position::BlockPos;

const FACE_STEP: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

const TRIANGLES: [usize; 6] = [0, 1, 2, 0, 2, 3];
fn box_faces(from: [f32; 3], to: [f32; 3]) -> [ModelQuad; 6] {
    Direction::ALL.map(|direction| {
        bake_flat_face(
            from,
            to,
            default_uv(from, to, direction),
            direction,
            Material {
                sprite: "horizon_xr:diagnostic_unit".into(),
                force_translucent: false,
            },
            -1,
        )
        .expect("XR sample cuboids use bounded Horizon model coordinates")
    })
}

fn unit_faces() -> &'static [ModelQuad; 6] {
    static FACES: OnceLock<[ModelQuad; 6]> = OnceLock::new();
    FACES.get_or_init(|| box_faces([0.; 3], [16.; 3]))
}

fn octant_faces() -> &'static [[ModelQuad; 6]; 8] {
    static FACES: OnceLock<[[ModelQuad; 6]; 8]> = OnceLock::new();
    FACES.get_or_init(|| {
        std::array::from_fn(|i| {
            let from = [
                (i & 1) as f32 * 8.,
                (i >> 2) as f32 * 8.,
                ((i >> 1) & 1) as f32 * 8.,
            ];
            box_faces(from, from.map(|p| p + 8.))
        })
    })
}

fn shade(direction: Direction) -> u8 {
    // Diagnostic lighting is deliberately simple; no light engine is run.
    match direction {
        Direction::Down => 132,
        Direction::Up => 255,
        Direction::North => 183,
        Direction::South => 221,
        Direction::West => 202,
        Direction::East => 176,
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    columns: BTreeMap<(i32, i32), Vec<TerrainVertex>>,
}

impl Cache {
    pub(crate) fn dirty_block(&mut self, p: [i32; 3]) {
        let [x, y, z] = p;
        let key = |x, y, z| {
            let at = BlockPos::new(x, y, z).chunk();
            (at.x, at.z)
        };
        let own = key(x, y, z);
        self.columns.remove(&own);
        // Dirtied world faces on either side of an edge must be rebuilt.
        for neighbor in [
            key(x - 1, y, z),
            key(x + 1, y, z),
            key(x, y, z - 1),
            key(x, y, z + 1),
        ] {
            if neighbor != own {
                self.columns.remove(&neighbor);
            }
        }
    }

    pub(crate) fn shift_z_window(
        &mut self,
        old: std::ops::RangeInclusive<i32>,
        new: std::ops::RangeInclusive<i32>,
    ) {
        self.shift_axis(old, new, |(_, z)| z);
    }

    pub(crate) fn shift_x_window(
        &mut self,
        old: std::ops::RangeInclusive<i32>,
        new: std::ops::RangeInclusive<i32>,
    ) {
        self.shift_axis(old, new, |(x, _)| x);
    }

    fn shift_axis(
        &mut self,
        old: std::ops::RangeInclusive<i32>,
        new: std::ops::RangeInclusive<i32>,
        coordinate: impl Fn((i32, i32)) -> i32,
    ) {
        let before = (*old.start() >> 4, *old.end() >> 4);
        let after = (*new.start() >> 4, *new.end() >> 4);
        self.columns.retain(|&key, _| {
            let at = coordinate(key);
            (after.0..=after.1).contains(&at)
                && (at > before.0) == (at > after.0)
                && (at < before.1) == (at < after.1)
        });
    }

    pub(crate) fn mesh(
        &mut self,
        xs: std::ops::RangeInclusive<i32>,
        ys: std::ops::RangeInclusive<i32>,
        zs: std::ops::RangeInclusive<i32>,
        scale: f32,
        block: impl Fn([i32; 3]) -> Option<u16>,
    ) -> Vec<u8> {
        let out: Vec<_> = (xs.start() >> 4..=xs.end() >> 4)
            .flat_map(|x| (zs.start() >> 4..=zs.end() >> 4).map(move |z| (x, z)))
            .collect();
        let mut bytes = Vec::new();
        for (cx, cz) in out {
            let vertices = self.columns.entry((cx, cz)).or_insert_with(|| {
                let x = (*xs.start()).max(cx * 16)..=(*xs.end()).min(cx * 16 + 15);
                let z = (*zs.start()).max(cz * 16)..=(*zs.end()).min(cz * 16 + 15);
                column(x, ys.clone(), z, scale, &block)
            });
            bytes.extend_from_slice(bytemuck::cast_slice(vertices));
        }
        bytes
    }
}

fn face_layer(material: u16, side: [i32; 3]) -> u16 {
    use crate::preview_registry::{
        CRAFTING_TABLE, OAK_PLANKS, PLANK_SPRITE, TABLE_SIDE, TABLE_TOP,
    };
    match material {
        CRAFTING_TABLE => match side[1] {
            1 => TABLE_TOP,
            -1 => PLANK_SPRITE,
            _ => TABLE_SIDE,
        },
        OAK_PLANKS
        | crate::preview_shapes::OAK_SLAB_BOTTOM
        | crate::preview_shapes::OAK_SLAB_TOP
        | crate::preview_shapes::OAK_SLAB_DOUBLE => PLANK_SPRITE,
        crate::preview_shapes::STONE_SLAB_DOUBLE => 3,
        material if crate::preview_shapes::is_partial(material) => 3,
        _ => material,
    }
}

fn column(
    xs: std::ops::RangeInclusive<i32>,
    ys: std::ops::RangeInclusive<i32>,
    zs: std::ops::RangeInclusive<i32>,
    scale: f32,
    block: &impl Fn([i32; 3]) -> Option<u16>,
) -> Vec<TerrainVertex> {
    use crate::preview_shapes::{is_partial, mask, solid};
    let mut out = Vec::new();
    for x in xs {
        for y in ys.clone() {
            for z in zs.clone() {
                let base = [x, y, z];
                let Some(material) = block(base) else {
                    continue;
                };
                let model = crate::preview_models::cube(material);
                let neighbor_is_partial = FACE_STEP
                    .into_iter()
                    .any(|[dx, dy, dz]| block([x + dx, y + dy, z + dz]).is_some_and(is_partial));
                if is_partial(material) || neighbor_is_partial {
                    let bits = mask(material);
                    for (i, faces) in octant_faces().iter().enumerate() {
                        if bits & (1 << i) == 0 {
                            continue;
                        }
                        let sub = [
                            2 * x + (i & 1) as i32,
                            2 * y + (i >> 2) as i32,
                            2 * z + ((i >> 1) & 1) as i32,
                        ];
                        for (index, (face, [dx, dy, dz])) in faces.iter().zip(FACE_STEP).enumerate()
                        {
                            if !solid([sub[0] + dx, sub[1] + dy, sub[2] + dz], block) {
                                let (uv, layer) = model.map_or(
                                    (face.uv, face_layer(material, [dx, dy, dz])),
                                    |cube| {
                                        let (source, layer) = &cube[index];
                                        (face.positions.map(|p| sample_uv(source, p)), *layer)
                                    },
                                );
                                emit(&mut out, face, uv, base, scale, layer);
                            }
                        }
                    }
                } else {
                    for (index, [dx, dy, dz]) in FACE_STEP.into_iter().enumerate() {
                        if block([x + dx, y + dy, z + dz]).is_none() {
                            let (face, layer) = model.map_or_else(
                                || (&unit_faces()[index], face_layer(material, [dx, dy, dz])),
                                |cube| (&cube[index].0, cube[index].1),
                            );
                            emit(&mut out, face, face.uv, base, scale, layer);
                        }
                    }
                }
            }
        }
    }
    out
}

// Full-cube models span the whole face; sample their affine UVs when an
// adjacent slab/stair forces us to emit only a face fragment.
fn sample_uv(quad: &ModelQuad, p: [f32; 3]) -> [f32; 2] {
    use glam::Vec3;
    let origin = Vec3::from_array(quad.positions[0]);
    let offset = Vec3::from_array(p) - origin;
    let u = Vec3::from_array(quad.positions[1]) - origin;
    let v = Vec3::from_array(quad.positions[3]) - origin;
    let s = offset.dot(u) / u.length_squared();
    let t = offset.dot(v) / v.length_squared();
    std::array::from_fn(|i| {
        let start = quad.uv[0][i];
        (start + s * (quad.uv[1][i] - start) + t * (quad.uv[3][i] - start)).clamp(0., 1.)
    })
}

fn emit(
    out: &mut Vec<TerrainVertex>,
    face: &ModelQuad,
    uv: [[f32; 2]; 4],
    base: [i32; 3],
    scale: f32,
    layer: u16,
) {
    let shade = shade(face.facing);
    let color = u32::from_le_bytes([shade, shade, shade, 255]);
    for i in TRIANGLES {
        let p = std::array::from_fn(|axis| (base[axis] as f32 + face.positions[i][axis]) * scale);
        out.push(TerrainVertex::new(
            p,
            uv[i],
            layer | OPAQUE_LAYER,
            color,
            240,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefetch_removes_the_exterior_face_at_the_old_window_edge() {
        let mut cache = Cache::default();
        let meshes_boundary = |bytes: Vec<u8>| {
            let v: &[TerrainVertex] = bytemuck::cast_slice(&bytes);
            v.chunks_exact(6)
                .any(|q| q.iter().all(|v| v.pos[2] == -16.))
        };
        let old = -16..=-1;
        let new = -32..=-1;
        let mesh_for = |cache: &mut Cache, range: std::ops::RangeInclusive<i32>| {
            cache.mesh(0..=0, 0..=0, range.clone(), 1., |[x, y, z]| {
                (x == 0 && y == 0 && range.contains(&z)).then_some(3)
            })
        };
        assert!(meshes_boundary(mesh_for(&mut cache, old.clone())));
        cache.shift_z_window(old, new.clone());
        assert!(!meshes_boundary(mesh_for(&mut cache, new)));
    }

    #[test]
    fn prefetch_removes_the_exterior_face_at_the_old_east_edge() {
        let mut cache = Cache::default();
        let meshes_boundary = |bytes: Vec<u8>| {
            let v: &[TerrainVertex] = bytemuck::cast_slice(&bytes);
            v.chunks_exact(6).any(|q| q.iter().all(|v| v.pos[0] == 16.))
        };
        let old = 0..=15;
        let new = 0..=31;
        let mesh_for = |cache: &mut Cache, range: std::ops::RangeInclusive<i32>| {
            cache.mesh(range.clone(), 0..=0, 0..=0, 1., |[x, y, z]| {
                (z == 0 && y == 0 && range.contains(&x)).then_some(3)
            })
        };
        assert!(meshes_boundary(mesh_for(&mut cache, old.clone())));
        cache.shift_x_window(old, new.clone());
        assert!(!meshes_boundary(mesh_for(&mut cache, new)));
    }

    #[test]
    fn slab_only_covers_lower_half_of_neighboring_cube_face() {
        let terrain = column(-1..=0, 0..=0, 0..=0, 1., &|[x, y, z]| match (x, y, z) {
            (-1, 0, 0) => Some(3),
            (0, 0, 0) => Some(crate::preview_shapes::SLAB_BOTTOM),
            _ => None,
        });
        // Along x=0, only the upper half of the full block is exposed.
        let seam: Vec<_> = terrain
            .chunks_exact(6)
            .filter(|quad| quad.iter().all(|v| v.pos[0] == 0.))
            .collect();
        assert_eq!(seam.len(), 2);
        assert!(seam.iter().flat_map(|q| q.iter()).all(|v| v.pos[1] >= 0.5));
    }

    #[test]
    fn planks_use_their_own_texture_on_all_six_faces() {
        use crate::preview_registry::{OAK_PLANKS, PLANK_SPRITE};
        let mesh = column(0..=0, 0..=0, 0..=0, 1., &|p| {
            (p == [0, 0, 0]).then_some(OAK_PLANKS)
        });
        assert_eq!(mesh.len(), 36);
        assert!(mesh.iter().all(|v| v.layer == OPAQUE_LAYER | PLANK_SPRITE));
    }

    #[test]
    fn wood_rings_only_face_the_registered_axis() {
        use crate::preview_registry::{BARK, LOG_X, LOG_Y, LOG_Z, RINGS};
        for (material, axis) in [(LOG_X, 0), (LOG_Y, 1), (LOG_Z, 2)] {
            let terrain = column(0..=0, 0..=0, 0..=0, 1., &|p| {
                (p == [0; 3]).then_some(material)
            });
            let (mut rings, mut bark) = (0, 0);
            for quad in terrain.chunks_exact(6) {
                match quad[0].layer {
                    layer if layer == OPAQUE_LAYER | RINGS => {
                        assert!(quad.iter().all(|v| v.pos[axis] == quad[0].pos[axis]));
                        rings += 1;
                    }
                    layer if layer == OPAQUE_LAYER | BARK => {
                        let parallel = quad
                            .iter()
                            .find(|v| {
                                (v.pos[axis] - quad[0].pos[axis]).abs() > 0.9
                                    && (0..3)
                                        .filter(|i| *i != axis)
                                        .all(|i| (v.pos[i] - quad[0].pos[i]).abs() < 0.001)
                            })
                            .expect("bark has an edge along the log axis");
                        assert_eq!(parallel.uv[0], quad[0].uv[0]);
                        assert_ne!(parallel.uv[1], quad[0].uv[1]);
                        bark += 1;
                    }
                    other => panic!("unexpected material layer {other}"),
                }
            }
            assert_eq!((rings, bark), (2, 4));
        }
    }

    #[test]
    fn clipped_log_keeps_uvs_from_the_full_rotated_face() {
        use crate::preview_registry::LOG_Z;
        let terrain = |slab| {
            column(0..=1, 0..=0, 0..=0, 1., &|p| match p {
                [0, 0, 0] => Some(LOG_Z),
                [1, 0, 0] if slab => Some(crate::preview_shapes::SLAB_BOTTOM),
                _ => None,
            })
        };
        let open = terrain(false);
        let clipped = terrain(true);
        let east = |v: &&TerrainVertex| {
            v.pos[0] == 1.
                && v.pos[1] == 1.
                && v.pos[2] == 1.
                && v.layer == OPAQUE_LAYER | crate::preview_registry::BARK
                && v.color == 0xffb0b0b0
        };
        let original = open.iter().find(east).unwrap();
        let fragment = clipped.iter().find(east).unwrap();
        assert_eq!(original.uv, fragment.uv);
        assert!(clipped.iter().any(|v| v.pos == [1., 0.5, 0.5]
            && v.layer == original.layer
            && v.color == original.color
            && v.uv == [16384, 16384]));
    }

    #[test]
    fn baked_faces_have_expected_winding_and_unit_uvs() {
        for (quad, want) in unit_faces().iter().zip(Direction::ALL) {
            assert_eq!(quad.facing, want);
            assert_eq!(horizon_assets::bake::facing(&quad.positions), Some(want));
            assert!(quad.uv.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
        }
    }

    #[test]
    fn remeshing_an_edge_invalidates_its_neighbor_but_not_an_unrelated_column() {
        let mut cache = Cache::default();
        let left = [-1, 0, 0];
        let right = [0, 0, 0];
        let far = [16, 0, 0];
        let with_edge = cache.mesh(-1..=16, 0..=0, 0..=0, 1.0, |p| {
            [left, right, far].contains(&p).then_some(3)
        });
        assert_eq!(with_edge.len(), 16 * 6 * 24); // adjoining pair has ten visible faces, far cube six.
        cache.dirty_block(left);
        assert!(!cache.columns.contains_key(&(-1, 0)));
        assert!(!cache.columns.contains_key(&(0, 0)));
        assert!(cache.columns.contains_key(&(1, 0)));
        let after = cache.mesh(-1..=16, 0..=0, 0..=0, 1.0, |p| {
            [right, far].contains(&p).then_some(3)
        });
        assert_eq!(after.len(), 12 * 6 * 24); // right cube's west face was restored.
    }
}
