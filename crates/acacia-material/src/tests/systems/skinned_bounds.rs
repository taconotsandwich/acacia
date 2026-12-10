use super::*;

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
fn per_camera_visibility_uses_current_skin_and_morph_bounds() {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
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
    let camera = make_camera();
    let camera_entity = Entity::new(99, 1);
    let job = CameraRenderJob {
        entity: camera_entity,
        settings: camera_settings(&world, camera_entity, &camera),
        camera,
        transform: GlobalTransform3D::identity(),
        zone_query: None,
        zone_anchor: None,
        is_main: true,
    };
    rebuild_visibility_for_camera(&mut world, &job);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(-100.0, 0.0, 0.0))],
        vec![acacia_core::SkinInfluence::from_arrays([0; 4], [1.0, 0.0, 0.0, 0.0])],
    );
    world.insert(entity, renderer);
    rebuild_visibility_for_camera(&mut world, &job);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    {
        let renderer = world.get_component_mut::<SkinnedMeshRenderer3D>(entity).unwrap();
        renderer.set_skin_matrices(vec![Mat4::IDENTITY]);
        let shift = acacia_render3d::MorphTargetSet::new(std::sync::Arc::new(ShiftTarget));
        renderer.set_morphs(
            std::sync::Arc::new(shift),
            vec![acacia_render3d::MorphWeight { target: 0, weight: 1.0 }],
        );
    }
    rebuild_visibility_for_camera(&mut world, &job);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(world.set_component_enabled::<SkinnedMeshRenderer3D>(entity, false));
    rebuild_visibility_for_camera(&mut world, &job);
    assert!(!world.resource::<VisibilityBitset3D>().test(entity.index()));
    assert!(world.set_component_enabled::<SkinnedMeshRenderer3D>(entity, true));
    rebuild_visibility_for_camera(&mut world, &job);
    assert!(world.resource::<VisibilityBitset3D>().test(entity.index()));
}
