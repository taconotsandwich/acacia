use super::*;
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
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");
    world.insert_resource(VisibilityBitset3D::default());
    world.insert_resource(InstanceTable::default());

    let camera_entity = world.spawn();
    let camera = make_camera();
    world.insert(camera_entity, camera);
    world.insert(camera_entity, GlobalTransform3D::identity());

    let entity = world.spawn();
    world.insert(
        entity,
        GlobalTransform3D {
            position: Vec3::new(100.0, 0.0, 5.0),
            ..GlobalTransform3D::identity()
        },
    );
    world.insert(
        entity,
        MeshFilter3D {
            mesh: loaded_mesh_handle(3),
            lod_meshes: Vec::new(),
        },
    );
    world.insert(entity, MeshRenderer3D::default());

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

    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(-100.0, 0.0, 0.0))],
        vec![acacia_core::SkinInfluence::from_arrays([0; 4], [1.0, 0.0, 0.0, 0.0])],
    );
    world.insert(entity, renderer);
    run_step(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(slot_center_x(&world) < 60.0);

    {
        let renderer = world.get_component_mut::<SkinnedMeshRenderer3D>(entity).unwrap();
        renderer.set_skin_matrices(vec![Mat4::IDENTITY]);
        let shift = acacia_render3d::MorphTargetSet::new(std::sync::Arc::new(ShiftTarget));
        renderer.set_morphs(
            std::sync::Arc::new(shift),
            vec![acacia_render3d::MorphWeight { target: 0, weight: 1.0 }],
        );
    }
    run_step(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(slot_center_x(&world) < 60.0);

    assert!(world.set_component_enabled::<SkinnedMeshRenderer3D>(entity, false));
    run_step(&mut world);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!((slot_center_x(&world) - 100.0).abs() < 1e-3);

    assert!(world.set_component_enabled::<SkinnedMeshRenderer3D>(entity, true));
    run_step(&mut world);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(slot_center_x(&world) < 60.0);
}
