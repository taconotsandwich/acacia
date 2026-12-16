use super::*;

#[test]
fn screen_size_decreases_with_distance() {
    let fov_y = std::f32::consts::FRAC_PI_2;
    let viewport = 1080.0;
    let radius = 1.0;

    let mut prev = f32::MAX;
    for i in 1..=100 {
        let distance = i as f32;
        let size = lod_screen_size(radius, distance, fov_y, viewport);
        assert!(
            size < prev,
            "screen size should decrease with distance: d={distance}, size={size}, prev={prev}"
        );
        assert!(size > 0.0, "screen size should be positive");
        prev = size;
    }
}

#[test]
fn screen_size_returns_viewport_height_at_zero_distance() {
    let fov_y = std::f32::consts::FRAC_PI_4;
    let viewport = 720.0;
    let result = lod_screen_size(1.0, 0.0, fov_y, viewport);
    assert_eq!(result, viewport);
}

#[test]
fn screen_size_returns_viewport_height_at_negative_distance() {
    let result = lod_screen_size(1.0, -5.0, 1.0, 1080.0);
    assert_eq!(result, 1080.0);
}

#[test]
fn screen_size_approaches_zero_at_large_distance() {
    let fov_y = std::f32::consts::FRAC_PI_2;
    let size = lod_screen_size(1.0, 1_000_000.0, fov_y, 1080.0);
    assert!(
        size < 0.01,
        "screen size should approach zero at large distance, got {size}"
    );
}

#[test]
fn screen_size_scales_with_radius() {
    let fov_y = std::f32::consts::FRAC_PI_2;
    let viewport = 1080.0;
    let distance = 10.0;
    let size_small = lod_screen_size(1.0, distance, fov_y, viewport);
    let size_large = lod_screen_size(2.0, distance, fov_y, viewport);
    let ratio = size_large / size_small;
    assert!(
        (ratio - 2.0).abs() < 1e-5,
        "screen size should scale linearly with radius, ratio={ratio}"
    );
}

#[test]
fn screen_size_scales_with_viewport_height() {
    let fov_y = std::f32::consts::FRAC_PI_2;
    let distance = 10.0;
    let size_720 = lod_screen_size(1.0, distance, fov_y, 720.0);
    let size_1080 = lod_screen_size(1.0, distance, fov_y, 1080.0);
    let ratio = size_1080 / size_720;
    assert!(
        (ratio - 1.5).abs() < 1e-5,
        "screen size should scale with viewport height, ratio={ratio}"
    );
}

#[test]
fn screen_size_many_distances() {
    // Test monotone decreasing property across many distance values
    let fov_y = std::f32::consts::FRAC_PI_3;
    let viewport = 1080.0;
    let radius = 2.5;

    let distances: Vec<f32> = (1..=1000).map(|i| i as f32 * 0.1).collect();
    let mut prev = f32::MAX;
    for &d in &distances {
        let size = lod_screen_size(radius, d, fov_y, viewport);
        assert!(
            size <= prev,
            "monotone decreasing violated at d={d}: size={size} > prev={prev}"
        );
        assert!(size.is_finite(), "size must be finite at d={d}");
        prev = size;
    }
}

#[test]
fn lod_config_default_values() {
    let config = LodConfig::default();
    assert!((config.hysteresis_factor - 0.05).abs() < f32::EPSILON);
}

#[test]
fn lod_index_default() {
    let idx = LodIndex::default();
    assert_eq!(idx.0, 0);
}

#[test]
fn lod_crossfade_default_is_zero() {
    let crossfade = LodCrossfade::default();
    assert_eq!(crossfade.0, 0.0);
}

#[test]
fn select_lod_level_clamps_when_only_one_mesh() {
    let (level, crossfade) = select_lod_level(0.001, 1, 0, 0.05, lod_threshold);
    assert_eq!(level, 0);
    assert_eq!(crossfade, 0.0);
}

#[test]
fn select_lod_level_picks_finest_when_close() {
    let very_close = LOD0_SCREEN_THRESHOLD * 4.0;
    let (level, crossfade) = select_lod_level(very_close, 3, 0, 0.05, lod_threshold);
    assert_eq!(level, 0);
    assert_eq!(crossfade, 0.0);
}

#[test]
fn select_lod_level_picks_middle_at_intermediate_size() {
    // Land solidly between the level-0 (256) and level-1 (128) boundaries
    // so the entity should select level 1 with three available LODs.
    let between = (LOD0_SCREEN_THRESHOLD + LOD0_SCREEN_THRESHOLD * LOD_CROSSOVER_RATIO) * 0.5;
    let (level, _) = select_lod_level(between, 3, 0, 0.05, lod_threshold);
    assert_eq!(level, 1);
}

#[test]
fn select_lod_level_picks_coarsest_when_far() {
    let far = LOD0_SCREEN_THRESHOLD * 0.01;
    let (level, crossfade) = select_lod_level(far, 3, 0, 0.05, lod_threshold);
    assert_eq!(level, 2);
    // At the coarsest level there is no further level to crossfade to.
    assert_eq!(crossfade, 0.0);
}

#[test]
fn select_lod_level_emits_crossfade_in_hysteresis_band() {
    // Sit exactly on the level-0/level-1 boundary; crossfade should be a
    // half-blend between the two LODs.
    let hysteresis = 0.1;
    let (level, crossfade) = select_lod_level(LOD0_SCREEN_THRESHOLD, 3, 0, hysteresis, lod_threshold);
    assert_eq!(level, 0);
    assert!(
        crossfade > 0.0 && crossfade < 1.0,
        "expected partial crossfade at the boundary, got {crossfade}"
    );
    assert!(
        (crossfade - 0.5).abs() < 1e-4,
        "boundary should sit at the band midpoint, got {crossfade}"
    );
}

#[test]
fn select_lod_level_holds_level_inside_hysteresis_band() {
    // An entity that was on level 1 and is now slightly above the
    // level-0/level-1 boundary must NOT immediately jump back to level 0.
    let hysteresis = 0.1;
    let just_above = LOD0_SCREEN_THRESHOLD * 1.05;
    let (level_from_one, _) = select_lod_level(just_above, 3, 1, hysteresis, lod_threshold);
    assert_eq!(
        level_from_one, 1,
        "previous level should stick inside the band"
    );

    // Conversely, an entity that was on level 0 and is now slightly below
    // the boundary must also stick.
    let just_below = LOD0_SCREEN_THRESHOLD * 0.95;
    let (level_from_zero, _) = select_lod_level(just_below, 3, 0, hysteresis, lod_threshold);
    assert_eq!(
        level_from_zero, 0,
        "previous level should stick inside the band"
    );
}

#[test]
fn select_lod_level_transitions_after_leaving_band() {
    let hysteresis = 0.1;
    // Leaving the high side of the band sends a previously-on-level-1
    // entity back up to level 0.
    let high_outside = LOD0_SCREEN_THRESHOLD * (1.0 + hysteresis) * 1.01;
    let (level, _) = select_lod_level(high_outside, 3, 1, hysteresis, lod_threshold);
    assert_eq!(level, 0);

    // Leaving the low side of the band drops a previously-on-level-0
    // entity to level 1.
    let low_outside = LOD0_SCREEN_THRESHOLD * (1.0 - hysteresis) * 0.99;
    let (level, _) = select_lod_level(low_outside, 3, 0, hysteresis, lod_threshold);
    assert_eq!(level, 1);
}

#[test]
fn lod_select_system_writes_index_and_crossfade_for_visible_entity() {
    use crate::camera3d::{Camera3D, ProjectionType};
    use crate::components::MeshFilter;
    use crate::visibility::VisibilityBitset3D;
    use acacia_core::AssetId;
    use acacia_core::Aabb3D;
    use acacia_ecs::{WorldTransform3D, IntoSystem, System, World};
    use acacia_gpu::GpuTextureId;
    use acacia_loader::Handle;
    use acacia_mesh::{Mesh, MeshVertexAttributes};
    use acacia_render::frame_target::{FrameTarget, FrameTargetKind};
    use glam::{Quat, Vec3};

    fn make_unit_mesh_handle() -> Handle<Mesh> {
        let mesh = Mesh {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: Vec::new(),
            vertex_format: MeshVertexAttributes::Position,
            bounds: Aabb3D::new(Vec3::NEG_ONE, Vec3::ONE),
            lods: Vec::new(),
        };
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(mesh);
        handle
    }

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(LodConfig::default());
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        1920,
        1080,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ));

    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection_type: ProjectionType::Perspective {
                fov_y: std::f32::consts::FRAC_PI_2,
                aspect: 1.0,
                near: 0.1,
                far: 1000.0,
            },
            priority: 0,
            ..Default::default()
        },
    );
    world.add_component(camera, WorldTransform3D::identity());

    let mesh_handle = make_unit_mesh_handle();
    let lod_handles = vec![
        mesh_handle.clone(),
        mesh_handle.clone(),
        mesh_handle.clone(),
    ];

    let entity = world.spawn();
    world.add_component(
        entity,
        WorldTransform3D {
            position: Vec3::new(0.0, 0.0, -50.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        entity,
        MeshFilter {
            mesh: mesh_handle,
            lod_meshes: lod_handles,
        },
    );
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(entity.index(), true);

    let mut system = lod_select_system.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    system.flush_commands(&mut world);

    assert!(
        world.get_component::<LodIndex>(entity).is_some(),
        "LodIndex should be written for visible LOD entity"
    );
    assert!(
        world.get_component::<LodCrossfade>(entity).is_some(),
        "LodCrossfade should be written for visible LOD entity"
    );
}
