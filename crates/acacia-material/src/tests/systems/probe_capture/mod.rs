use super::*;
#[test]
fn mirrored_face_camera_rays_match_the_shared_cube_convention() {
    let uv = Vec2::new(0.37, -0.21);
    for face in 0..6 {
        let (direction, up) = face_axes(face);
        let transform = GlobalTransform3D {
            rotation: Quat::from_mat3(&Mat3::from_cols(up.cross(direction), up, direction)),
            ..Default::default()
        };
        let camera = Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_2,
                aspect: 1.0,
                near: 0.05,
                far: 1000.0,
            },
            ..Default::default()
        };
        // The copy mirrors X; texture V down maps to clip Y up.
        let inverse = (camera.projection_matrix() * camera.view_matrix(&transform)).inverse();
        let got = inverse
            .project_point3(Vec3::new(-uv.x, -uv.y, 0.5))
            .normalize();
        let expected = match face {
            0 => Vec3::new(1.0, -uv.y, -uv.x),
            1 => Vec3::new(-1.0, -uv.y, uv.x),
            2 => Vec3::new(uv.x, 1.0, uv.y),
            3 => Vec3::new(uv.x, -1.0, -uv.y),
            4 => Vec3::new(uv.x, -uv.y, 1.0),
            _ => Vec3::new(-uv.x, -uv.y, -1.0),
        }
        .normalize();
        assert!(
            (got - expected).length() < 0.00001,
            "face{face}: {got:?} vs {expected:?}"
        );
    }
}
