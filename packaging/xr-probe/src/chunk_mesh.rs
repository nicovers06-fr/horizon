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

fn face_layer(material: u16, face: Direction) -> u16 {
    use crate::preview_registry::{BARK, LOG_X, LOG_Y, LOG_Z, RINGS};
    use Direction::*;
    if crate::preview_shapes::is_partial(material) {
        return 3;
    }
    match (material, face) {
        (0, Up) => 0,
        (0, _) => 1,
        (LOG_X, West | East) | (LOG_Y, Down | Up) | (LOG_Z, North | South) => RINGS,
        (LOG_X | LOG_Y | LOG_Z, _) => BARK,
        _ => material,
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
                        for (face, [dx, dy, dz]) in faces.iter().zip(FACE_STEP) {
                            if !solid([sub[0] + dx, sub[1] + dy, sub[2] + dz], block) {
                                emit(&mut out, face, base, scale, material);
                            }
                        }
                    }
                } else {
                    for (face, [dx, dy, dz]) in unit_faces().iter().zip(FACE_STEP) {
                        if block([x + dx, y + dy, z + dz]).is_none() {
                            emit(&mut out, face, base, scale, material);
                        }
                    }
                }
            }
        }
    }
    out
}

fn emit(out: &mut Vec<TerrainVertex>, face: &ModelQuad, base: [i32; 3], scale: f32, material: u16) {
    let layer = face_layer(material, face.facing);
    let shade = shade(face.facing);
    let color = u32::from_le_bytes([shade, shade, shade, 255]);
    for i in TRIANGLES {
        let p = std::array::from_fn(|axis| (base[axis] as f32 + face.positions[i][axis]) * scale);
        out.push(TerrainVertex::new(
            p,
            face.uv[i],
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
    fn wood_rings_only_face_the_registered_axis() {
        use crate::preview_registry::{BARK, LOG_X, LOG_Y, LOG_Z, RINGS};
        use Direction::*;
        assert_eq!(
            [West, East, Down, Up, North, South].map(|f| face_layer(LOG_X, f)),
            [RINGS, RINGS, BARK, BARK, BARK, BARK]
        );
        assert_eq!(
            [West, East, Down, Up, North, South].map(|f| face_layer(LOG_Y, f)),
            [BARK, BARK, RINGS, RINGS, BARK, BARK]
        );
        assert_eq!(
            [West, East, Down, Up, North, South].map(|f| face_layer(LOG_Z, f)),
            [BARK, BARK, BARK, BARK, RINGS, RINGS]
        );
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
