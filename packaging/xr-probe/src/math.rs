use glam::{Mat4, Quat, Vec3, Vec4};
use openxr::{Fovf, Posef};

pub(crate) fn pose(value: Posef) -> Mat4 {
    let q = value.orientation;
    let p = value.position;
    Mat4::from_rotation_translation(
        Quat::from_xyzw(q.x, q.y, q.z, q.w).normalize(),
        Vec3::new(p.x, p.y, p.z),
    )
}

// Right-handed view, Z in [0, 1], Vulkan positive-height viewport (Y downward).
pub(crate) fn projection(fov: Fovf, near: f32, far: f32) -> Mat4 {
    let (l, r, d, u) = (
        fov.angle_left.tan(),
        fov.angle_right.tan(),
        fov.angle_down.tan(),
        fov.angle_up.tan(),
    );
    Mat4::from_cols(
        Vec4::new(2.0 / (r - l), 0.0, 0.0, 0.0),
        Vec4::new(0.0, -2.0 / (u - d), 0.0, 0.0),
        Vec4::new(
            (r + l) / (r - l),
            -(u + d) / (u - d),
            -far / (far - near),
            -1.0,
        ),
        Vec4::new(0.0, 0.0, -far * near / (far - near), 0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use openxr::{Quaternionf, Vector3f};

    #[test]
    fn asymmetric_frustum_maps_near_top_left_and_far_right() {
        let fov = Fovf {
            angle_left: (-0.5_f32).atan(),
            angle_right: 1.0_f32.atan(),
            angle_up: 0.75_f32.atan(),
            angle_down: (-0.25_f32).atan(),
        };
        let p = projection(fov, 0.1, 10.0);
        let ndc = |v: Vec4| {
            let p = p * v;
            p.truncate() / p.w
        };
        assert!(ndc(Vec4::new(-0.05, 0.075, -0.1, 1.0)).abs_diff_eq(Vec3::new(-1., -1., 0.), 1e-5));
        assert!(ndc(Vec4::new(10., -2.5, -10., 1.0)).abs_diff_eq(Vec3::new(1., 1., 1.), 1e-5));
    }

    #[test]
    fn separated_eye_positions_produce_stereo_parallax() {
        let eye = |x| {
            pose(Posef {
                orientation: Quaternionf::IDENTITY,
                position: Vector3f { x, y: 0., z: 0. },
            })
            .inverse()
            .transform_point3(Vec3::new(0., 0., -2.))
        };
        assert!(eye(-0.032).abs_diff_eq(Vec3::new(0.032, 0., -2.), 1e-6));
        assert!(eye(0.032).abs_diff_eq(Vec3::new(-0.032, 0., -2.), 1e-6));
    }
}
