use super::*;
use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use glam::Quat;

#[test]
fn deformed_bounds_cover_weighted_skinning_morphs_and_negative_scale() {
    let base = Aabb3D::new(Vec3::NEG_ONE.to_script(), Vector3::ONE);
    let mut renderer = SkinnedMeshRenderer::default();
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
        matrices.clone().to_script(),
        SkinInfluences::new(
            vec![2],
            vec![
                SkinInfluence { joint: 0, weight: 0.3 },
                SkinInfluence { joint: 1, weight: 0.7 },
            ],
        )
        .expect("two influences"),
    );
    let deltas: Vec<_> = (0..64)
        .map(|index| [0.5 * (index as f32).sin(), 0.8 * (index as f32).cos(), -0.3])
        .collect();
    renderer.set_morphs_internal(morph_set(64, vec![(deltas.clone(), Vec::new())]), vec![weight(0, 1.0)]);
    let bounds = renderer.local_bounds(&base).unwrap();
    for (index, delta) in deltas.into_iter().enumerate() {
        let position =
            Vec3::new((index as f32 * 0.13).sin(), (index as f32 * 0.23).cos(), 0.2) + Vec3::from_array(delta);
        let deformed = matrices[0].transform_point3(position) * 0.3 + matrices[1].transform_point3(position) * 0.7;
        assert!(deformed.cmpge(bounds.min().to_glam() - Vec3::splat(1e-5)).all());
        assert!(deformed.cmple(bounds.max().to_glam() + Vec3::splat(1e-5)).all());
    }
    renderer.clear_morphs();
    renderer.clear_skinning();
    let bounds = renderer.local_bounds(&base).unwrap();
    assert_eq!(bounds.min(), base.min());
    assert_eq!(bounds.max(), base.max());
}

#[test]
fn unused_joints_do_not_inflate_bounds_and_invalid_inputs_are_uncullable() {
    let base = Aabb3D::new(Vec3::NEG_ONE.to_script(), Vector3::ONE);
    let mut renderer = renderer();
    renderer.set_skin_matrices(vec![
        Matrix4x4::IDENTITY,
        Mat4::from_translation(Vec3::splat(1000.0)).to_script(),
    ]);
    let bounds = renderer.local_bounds(&base).unwrap();
    assert_eq!(bounds.min(), base.min());
    assert_eq!(bounds.max(), base.max());
    renderer.set_morphs_internal(
        morph_set(1, vec![(vec![[f32::NAN, 0.0, 0.0]], Vec::new())]),
        vec![weight(0, 1.0)],
    );
    assert!(renderer.local_bounds(&base).is_none());
    let (_, radius) = crate::render_bounding_sphere(&base, &acacia_ecs::WorldTransform3D::identity(), Some(&renderer));
    assert_eq!(radius, f32::INFINITY);
}

#[test]
fn cpu_visibility_follows_skin_motion_outside_bind_pose() {
    use crate::{Camera3D, MeshFilter, VisibilityBitset3D};
    use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.insert_resource(VisibilityBitset3D::new());
    let camera = world.spawn();
    world.insert(camera, Camera3D::default());
    world.insert(camera, WorldTransform3D::identity());
    let entity = world.spawn();
    world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(100.0, 0.0, 5.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    let mesh = acacia_loader::Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    assert!(acacia_loader::engine::handle_set_loaded(
        &mesh,
        triangle_mesh(MeshVertexAttributes::Position)
    ));
    world.insert(entity, MeshFilter::from_asset_handle(mesh));
    let mut renderer = triangle_renderer();
    renderer.set_skin_matrices(vec![Mat4::from_translation(Vec3::new(-100.0, 0.0, 0.0)).to_script()]);
    world.insert(entity, renderer);
    let mut cull = crate::systems::frustum_cull_system.into_system();
    cull.initialize(&mut world);
    cull.run(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    world
        .get_component_mut::<SkinnedMeshRenderer>(entity)
        .unwrap()
        .clear_skinning();
    cull.run(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
}
