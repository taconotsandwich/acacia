use glam::{Affine3A, Quat, Vec3};

use super::*;

fn grey() -> BakeMaterial {
    BakeMaterial::diffuse(Vec3::splat(0.5))
}

#[test]
fn rejects_materials_that_would_create_or_hide_energy() {
    let mut scene = BakeScene::new();
    for material in [
        BakeMaterial::diffuse(Vec3::new(1.5, 0.5, 0.5)),
        BakeMaterial::diffuse(Vec3::new(-0.1, 0.5, 0.5)),
        BakeMaterial::diffuse(Vec3::new(f32::NAN, 0.5, 0.5)),
        BakeMaterial {
            emission: Vec3::new(0.0, -1.0, 0.0),
            ..grey()
        },
        BakeMaterial {
            emission: Vec3::splat(f32::INFINITY),
            ..grey()
        },
    ] {
        assert_eq!(
            scene.add_material(material),
            Err(BakeSceneError::InvalidMaterial)
        );
    }
    assert!(scene.add_material(BakeMaterial::diffuse(Vec3::ONE)).is_ok());
}

#[test]
fn rejects_meshes_it_cannot_trust() {
    let mut scene = BakeScene::new();
    let material = scene.add_material(grey()).unwrap();
    let positions = [Vec3::ZERO, Vec3::X, Vec3::Y];

    assert_eq!(
        scene.add_mesh(&positions, &[0, 1], Affine3A::IDENTITY, material),
        Err(BakeSceneError::PartialTriangle { index_count: 2 })
    );
    assert_eq!(
        scene.add_mesh(&positions, &[0, 1, 3], Affine3A::IDENTITY, material),
        Err(BakeSceneError::IndexOutOfRange {
            index: 3,
            vertex_count: 3
        })
    );
    assert_eq!(
        scene.add_mesh(
            &positions,
            &[0, 1, 2],
            Affine3A::from_scale(Vec3::splat(f32::NAN)),
            material
        ),
        Err(BakeSceneError::NonFinitePosition)
    );
    let mut other = BakeScene::new();
    other.add_material(grey()).unwrap();
    let foreign = other.add_material(grey()).unwrap();
    assert_eq!(
        scene.add_mesh(&positions, &[0, 1, 2], Affine3A::IDENTITY, foreign),
        Err(BakeSceneError::UnknownMaterial(foreign))
    );
    assert_eq!(scene.triangle_count(), 0);
}

#[test]
fn places_triangles_in_the_world_with_counter_clockwise_front_faces() {
    let mut scene = BakeScene::new();
    let material = scene.add_material(grey()).unwrap();
    let positions = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(2.0, 0.0, 0.0)];
    let transform = Affine3A::from_rotation_translation(
        Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        Vec3::new(0.0, 5.0, 0.0),
    );

    // The second triangle is degenerate (collinear) and is skipped.
    let added = scene
        .add_mesh(&positions, &[0, 1, 2, 0, 1, 3], transform, material)
        .unwrap();

    assert_eq!(added, 1);
    let triangle = scene.triangles()[0];
    assert!(triangle.vertices[0].abs_diff_eq(Vec3::new(0.0, 5.0, 0.0), 1e-6));
    assert!(triangle.vertices[2].abs_diff_eq(Vec3::new(0.0, 5.0, -1.0), 1e-6));
    // +Z in the mesh, turned to +Y by the rotation.
    assert!(triangle.normal.abs_diff_eq(Vec3::Y, 1e-6));
}
