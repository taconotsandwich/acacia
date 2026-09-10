use super::*;
use glam::Quat;

#[test]
fn deformed_bounds_cover_weighted_skinning_morphs_and_negative_scale() {
    let base = BoundingBox {
        min: [-1.0; 3],
        max: [1.0; 3],
    };
    let mut renderer = SkinnedMeshRenderer3D::default();
    let matrices = vec![
        Mat4::from_scale_rotation_translation(
            Vec3::new(-1.5, 0.7, 2.0),
            Quat::from_rotation_z(0.4),
            Vec3::new(20.0, 3.0, -2.0),
        ),
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.3, 2.0, 1.0),
            Quat::from_rotation_y(-0.8),
            Vec3::new(-4.0, 2.0, 7.0),
        ),
    ];
    renderer.set_skinning(
        matrices.clone(),
        vec![SkinInfluence {
            joints: [0, 1, 0, 0],
            weights: [0.3, 0.7, 0.0, 0.0],
        }],
    );
    let deltas: Vec<_> = (0..64)
        .map(|index| [0.5 * (index as f32).sin(), 0.8 * (index as f32).cos(), -0.3])
        .collect();
    renderer.set_morph_deltas(deltas.clone(), Vec::new());
    let bounds = renderer.local_bounds(&base).unwrap();
    for (index, delta) in deltas.into_iter().enumerate() {
        let position = Vec3::new(
            (index as f32 * 0.13).sin(),
            (index as f32 * 0.23).cos(),
            0.2,
        ) + Vec3::from_array(delta);
        let deformed = matrices[0].transform_point3(position) * 0.3
            + matrices[1].transform_point3(position) * 0.7;
        assert!(
            deformed
                .cmpge(Vec3::from_array(bounds.min) - Vec3::splat(1e-5))
                .all()
        );
        assert!(
            deformed
                .cmple(Vec3::from_array(bounds.max) + Vec3::splat(1e-5))
                .all()
        );
    }
    renderer.clear_morph_deltas();
    renderer.clear_skinning();
    let bounds = renderer.local_bounds(&base).unwrap();
    assert_eq!(bounds.min, base.min);
    assert_eq!(bounds.max, base.max);
}

#[test]
fn unused_joints_do_not_inflate_bounds_and_invalid_inputs_are_uncullable() {
    let base = BoundingBox {
        min: [-1.0; 3],
        max: [1.0; 3],
    };
    let mut renderer = renderer();
    renderer.set_skin_matrices(vec![
        Mat4::IDENTITY,
        Mat4::from_translation(Vec3::splat(1000.0)),
    ]);
    let bounds = renderer.local_bounds(&base).unwrap();
    assert_eq!(bounds.min, base.min);
    assert_eq!(bounds.max, base.max);
    renderer.set_morph_deltas(vec![[f32::NAN, 0.0, 0.0]], Vec::new());
    assert!(renderer.local_bounds(&base).is_none());
    let (_, radius) = crate::render_bounding_sphere(
        &base,
        &acacia_ecs::GlobalTransform3D::identity(),
        Some(&renderer),
    );
    assert_eq!(radius, f32::INFINITY);
}

#[test]
fn cpu_visibility_and_instance_bounds_follow_skin_motion_outside_bind_pose() {
    use crate::{Camera3D, InstanceBuffer, MeshFilter3D, VisibilityBitset3D};
    use acacia_ecs::{GlobalTransform3D, IntoSystem, System, World};
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(InstanceBuffer::new());
    let camera = world.spawn();
    world.insert(camera, Camera3D::default());
    world.insert(camera, GlobalTransform3D::identity());
    let entity = world.spawn();
    world.insert(
        entity,
        GlobalTransform3D {
            position: Vec3::new(100.0, 0.0, 5.0),
            ..GlobalTransform3D::identity()
        },
    );
    let mesh = acacia_loader::Handle::new(acacia_core::AssetId::new());
    mesh.set_loading();
    assert!(mesh.set_loaded(triangle_mesh(VertexFormat::Position)));
    world.insert(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    let mut renderer = triangle_renderer();
    renderer.set_skin_matrices(vec![Mat4::from_translation(Vec3::new(-100.0, 0.0, 0.0))]);
    world.insert(entity, renderer);
    let mut cull = crate::systems::frustum_cull_system.into_system();
    cull.initialize(&mut world);
    cull.run(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    let mut extract = crate::instance_buffer::extract_instance_buffer_system.into_system();
    extract.initialize(&mut world);
    extract.run(&mut world);
    {
        let buffer = world.resource::<InstanceBuffer>();
        assert_eq!(buffer.data().len(), 1);
        assert!(buffer.data()[0].bounds_radius >= 50.0);
    }
    world
        .get_component_mut::<SkinnedMeshRenderer3D>(entity)
        .unwrap()
        .clear_skinning();
    cull.run(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
}
