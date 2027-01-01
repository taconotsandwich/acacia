use super::*;
use acacia_core::Matrix4x4;
use acacia_core::engine::ToScript;
use acacia_ecs::{IntoSystem, System};
use acacia_render3d::InstanceTable;

/// One morph target moving its vertex 100 units along -X.
struct ShiftTarget;

impl acacia_render3d::MorphTargetSource for ShiftTarget {
    fn vertex_count(&self) -> u32 {
        1
    }

    fn target_count(&self) -> usize {
        1
    }

    fn target(&self, _index: usize) -> acacia_render3d::MorphTargetDeltas<'_> {
        acacia_render3d::MorphTargetDeltas {
            positions: &[[-100.0, 0.0, 0.0]],
            normals: &[],
        }
    }
}

#[test]
fn main_visibility_and_instance_table_use_current_skin_and_morph_bounds() {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");
    world.insert_resource(VisibilityBitset3D::default());
    world.insert_resource(InstanceTable::default());

    let camera_entity = world.spawn();
    let camera = make_camera();
    world.insert(camera_entity, camera);
    world.insert(camera_entity, WorldTransform3D::identity());

    let entity = world.spawn();
    world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(100.0, 0.0, 5.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    world.insert(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(3)),
    );
    world.insert(entity, MeshRenderer::default());

    let mut cull_sys = acacia_render3d::frustum_cull_system.into_system();
    cull_sys.initialize(&mut world);
    let mut run_step = |world: &mut World| {
        cull_sys.run(world);
        acacia_render3d::sync_instance_table(world);
    };

    let slot_center_x = |world: &World| {
        let table = world.resource::<InstanceTable>();
        let slot = table.slot_of(entity).expect("entity registered in InstanceTable");
        table.record(slot).bounds_center[0]
    };

    run_step(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!((slot_center_x(&world) - 100.0).abs() < 1e-3);

    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(-100.0, 0.0, 0.0)).to_script()],
        acacia_core::SkinInfluences::new(vec![1], vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }]).unwrap(),
    );
    world.insert(entity, renderer);
    run_step(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(slot_center_x(&world) < 60.0);

    {
        let mut renderer = world.get_component_mut::<SkinnedMeshRenderer>(entity).unwrap();
        renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY]);
        let shift = acacia_render3d::MorphTargetSet::new(std::sync::Arc::new(ShiftTarget));
        acacia_render3d::engine::skinned_mesh_set_morphs(
            &mut renderer,
            std::sync::Arc::new(shift),
            vec![acacia_render3d::MorphWeight { target: 0, weight: 1.0 }],
        );
    }
    run_step(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(slot_center_x(&world) < 60.0);

    assert!(world.set_component_enabled::<SkinnedMeshRenderer>(entity, false));
    run_step(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!((slot_center_x(&world) - 100.0).abs() < 1e-3);

    assert!(world.set_component_enabled::<SkinnedMeshRenderer>(entity, true));
    run_step(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(slot_center_x(&world) < 60.0);
}
