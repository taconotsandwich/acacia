use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Color, Vector3};

use acacia_app::App;
use acacia_ecs::{Entity, World};
use acacia_gpu::{BufferStore, GpuTextureId, TextureStore};
use acacia_light3d::{PointLight3D, ShadowState, SpotLight3D};
use acacia_material::light_buffer::{GpuLight3D, LightBuffer3D};
use acacia_material::shadow_feature::AcaciaShadowFeature;
use acacia_render::engine::RhiRenderGraph;
use acacia_render3d::Camera3D;

fn map_handle(app: &App) -> GpuTextureId {
    let mut output = RhiRenderGraph::new(SIZE, SIZE);
    acacia_render::engine::run_feature_passes(&AcaciaShadowFeature, &mut output, &app.world);
    output
        .imported_texture("shadow_point_cubes")
        .expect("output imports frame-owned cube map")
}

fn set_casts(world: &mut World, entity: Entity, shape: Shape, enabled: bool) {
    match shape {
        Shape::Rect(_) => world
            .get_component_mut::<RectLight>(entity)
            .unwrap()
            .set_casts_shadows(enabled),
        Shape::Disc(_) => world
            .get_component_mut::<DiscLight>(entity)
            .unwrap()
            .set_casts_shadows(enabled),
    }
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4)
}

#[test]
fn area_maps_serve_secondary_outputs_and_clear_reuse_and_resize_between_frames() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            face_view(&mut app, camera, 12.0);
            let mut config = app.world.resource_mut::<ShadowConfig>();
            config.filter = ShadowFilter::Hard;
            app.world.resource_mut::<ShadowDepthPipelineRes>().point_cube_pipeline = None;
            let light = area_light(
                &mut app,
                Scene {
                    shape,
                    casts_shadows: true,
                    blocker: None,
                    filter: ShadowFilter::Hard,
                    layered: true,
                    yaw: 0.0,
                    power: 4000.0,
                },
            );
            let primary = app.world.spawn();
            app.world.add_component(
                primary,
                Camera3D::default()
                    .with_priority(10)
                    .with_viewport(acacia_render::CameraViewport {
                        x: 0.0,
                        y: 0.0,
                        width: 0.125,
                        height: 0.125,
                    })
                    .expect("valid viewport"),
            );
            app.world.add_component(
                primary,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::splat(1000.0))
                    .to_world(),
            );
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            let handle = map_handle(&app);
            let blocker = shadow_occluder(&mut app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
            let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= shadowed[1].saturating_add(64),
                "secondary output {shape:?}: lit={lit:?}, shadow={shadowed:?}"
            );
            let visible = app.world.resource::<acacia_material::DrawLists>();
            assert!(
                visible.gbuffer.is_empty() && visible.forward_pbr.is_empty(),
                "the off-scene primary view must keep its empty visible lists"
            );
            drop(visible);
            assert_eq!(map_handle(&app), handle);
            let mut frame = RhiRenderGraph::frame_scoped(SIZE, SIZE);
            acacia_render::engine::run_feature_frame_passes(&AcaciaShadowFeature, &mut frame, &app.world);
            let compiled = frame.compile().expect("frame shadow graph compiles");
            let names = acacia_render::debug::compiled_pass_names(&frame, &compiled);
            assert_eq!(
                names
                    .iter()
                    .filter(|name| name.starts_with("shadow_point_cubes_layer_"))
                    .count(),
                4,
                "a 45-degree diagonal area emitter draws four active cube faces: {names:?}"
            );
            assert_eq!(
                names
                    .iter()
                    .filter(|name| name.starts_with("clear_shadow_point_cubes_layer_"))
                    .count(),
                2,
                "the two inactive cube faces are cleared on single-layer fallback: {names:?}"
            );
            assert_eq!(
                names.iter().filter(|name| name.starts_with("cull_shadow_")).count(),
                4,
                "one GPU cull feeds each active face: {names:?}"
            );
            assert_eq!(frame.imported_texture("shadow_point_cubes"), Some(handle));

            set_casts(&mut app.world, light, shape, false);
            let disabled = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(disabled, lit),
                "disabled casting must restore light: {disabled:?}, {lit:?}"
            );
            assert!(app.world.resource::<ShadowState>().slots_of(light, 0).is_none());
            assert_eq!(map_handle(&app), handle);
            set_casts(&mut app.world, light, shape, true);
            let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(near(restored, shadowed));
            let slots = app.world.resource::<ShadowState>().slots_of(light, 0).unwrap();
            assert_eq!((slots.start, slots.count), (0, 4));
            assert_eq!(map_handle(&app), handle);

            assert!(app.world.despawn(blocker));
            let cleared = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(cleared, lit),
                "removed caster must leave no stale depth: {cleared:?}, {lit:?}"
            );
            assert_eq!(map_handle(&app), handle);
            app.world.resource_mut::<ShadowConfig>().atlas_size = 4096;
            let resized = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(near(resized, lit));
            let resized_handle = map_handle(&app);
            assert_ne!(resized_handle, handle, "resolution change replaces the owned texture");
            assert!(app.world.resource::<TextureStore>().texture(handle).is_err());
            assert!(app.world.despawn(light));
            let removed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= removed[1].saturating_add(64));
            assert!(app.world.resource::<ShadowState>().light_slots.is_empty());
            assert_eq!(map_handle(&app), resized_handle);
        }
    }
}

fn spawn_light<L: Send + Sync + 'static>(app: &mut App, component: L) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, component);
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
            .to_world(),
    );
    entity
}

fn uploaded_lights(app: &App, gpu: &GpuDevice) -> Vec<GpuLight3D> {
    let lights = app.world.resource::<LightBuffer3D>();
    let buffers = app.world.resource::<BufferStore>();
    let buffer = buffers.get(lights.buffer).unwrap();
    let end = 16 + u64::from(lights.count) * std::mem::size_of::<GpuLight3D>() as u64;
    let bytes = pollster::block_on(gpu.read_buffer(buffer, 16..end, None)).unwrap();
    bytes
        .as_chunks::<{ std::mem::size_of::<GpuLight3D>() }>()
        .0
        .iter()
        .map(|record| bytemuck::pod_read_unaligned(record))
        .collect()
}

/// Check the shadow slots each light's record carries. The red channel of a
/// light's color marks its record.
fn check_slots(app: &App, gpu: &GpuDevice, entities: &[(Entity, f32)], expected_local_slots: usize) {
    let lights = uploaded_lights(app, gpu);
    assert_eq!(lights.len(), entities.len());
    let state = app.world.resource::<ShadowState>();
    assert_eq!(
        state.local_shadows.len(),
        expected_local_slots,
        "packed local shadow slot count"
    );
    for &(entity, marker) in entities {
        let (index, record) = lights
            .iter()
            .enumerate()
            .find(|(_, light)| light.color_intensity[0] == acacia_core::color::srgb_to_linear(marker))
            .unwrap();
        if let Some(slots) = state.slots_of(entity, index as u32) {
            assert_eq!(record.spot_angles[2], slots.start as f32);
            assert_eq!(record.spot_angles[3], slots.count as f32);
            let maps: Vec<_> = state
                .local_shadows
                .iter()
                .filter(|shadow| shadow.light_index == index as u32)
                .collect();
            assert_eq!(maps.len(), slots.count as usize);
            for map in maps {
                match map.kind {
                    acacia_light3d::shadow::LocalShadowKind::Spot => {
                        assert!(map.spot_array_index < acacia_light3d::shadow::MAX_SPOT_SHADOWS);
                    }
                    acacia_light3d::shadow::LocalShadowKind::PointFace => {
                        assert!(map.point_cube_index < acacia_light3d::shadow::MAX_POINT_SHADOWS);
                        assert!(map.face_index < acacia_light3d::shadow::POINT_SHADOW_FACE_COUNT);
                    }
                }
            }
        } else {
            assert_eq!(
                record.spot_angles[2],
                acacia_material::light_buffer::SHADOW_SLOT_DISABLED
            );
            assert_eq!(record.spot_angles[3], 0.0);
        }
    }
}

#[test]
fn area_slots_share_the_cube_budget_and_keep_uploaded_light_indices_on_overflow_and_reuse() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    app.world.resource_mut::<ShadowDepthPipelineRes>().point_cube_pipeline = None;
    app.world.resource_mut::<ShadowDepthPipelineRes>().spot_pipeline = None;
    let mut entities = Vec::new();
    let point = spawn_light(
        &mut app,
        PointLight3D::default()
            .with_color(Color::WHITE)
            .unwrap()
            .with_casts_shadows(true),
    );
    entities.push((point, 1.0));
    for index in 0..2 {
        let marker = (2.0 + index as f32) / 32.0;
        let entity = spawn_light(
            &mut app,
            SpotLight3D::default()
                .with_color(Color::new(marker, 1.0, 1.0, 1.0))
                .unwrap()
                .with_casts_shadows(true),
        );
        entities.push((entity, marker));
    }
    for index in 0..4 {
        let marker = (4.0 + index as f32) / 32.0;
        let entity = spawn_light(
            &mut app,
            RectLight::default()
                .with_color(Color::new(marker, 1.0, 1.0, 1.0))
                .unwrap()
                .with_casts_shadows(true),
        );
        entities.push((entity, marker));
    }
    let mut discs = Vec::new();
    for index in 0..4 {
        let marker = (8.0 + index as f32) / 32.0;
        let entity = spawn_light(
            &mut app,
            DiscLight::default()
                .with_color(Color::new(marker, 1.0, 1.0, 1.0))
                .unwrap()
                .with_casts_shadows(true),
        );
        entities.push((entity, marker));
        discs.push(entity);
    }
    render(&mut app, &target, &gpu);
    // 1 point (6) + 2 spots (2) + 4 rects (16) + 3 discs (12) = 36 slots; 4th disc overflows the 8 cubes.
    check_slots(&app, &gpu, &entities, 36);
    let last = *discs.last().unwrap();
    assert!(
        app.world.resource::<ShadowState>().slots_of(last, 10).is_none(),
        "9th cube-shadow light overflows and remains unshadowed"
    );
    let handle = map_handle(&app);
    app.world
        .get_component_mut::<PointLight3D>(point)
        .unwrap()
        .set_casts_shadows(false);
    render(&mut app, &target, &gpu);
    // 2 spots (2) + 4 rects (16) + 4 discs (16) = 34 slots across 8 area cubes + 2 spots.
    check_slots(&app, &gpu, &entities, 34);
    assert!(
        app.world.resource::<ShadowState>().slots_of(last, 10).is_some(),
        "freed cube is reused by the waiting area light"
    );
    assert!(app.world.resource::<ShadowState>().slots_of(point, 0).is_none());
    assert_eq!(map_handle(&app), handle);
}

fn spawn_offscreen_point(app: &mut App, offset: f32) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        PointLight3D::default()
            .with_intensity(0.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(1000.0 + offset, 1000.0, 1000.0))
            .to_world(),
    );
    entity
}

fn spawn_offscreen_spot(app: &mut App, offset: f32) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        SpotLight3D::default()
            .with_intensity(0.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(1000.0 + offset, 1000.0, 1000.0))
            .to_world(),
    );
    entity
}

fn spawn_offscreen_rect(app: &mut App, offset: f32) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        RectLight::default()
            .with_intensity(0.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(1000.0 + offset, 1000.0, 1000.0))
            .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4).to_script())
            .to_world(),
    );
    entity
}

#[test]
fn eight_casting_point_lights_saturate_the_cube_pool_until_one_stops_casting() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    app.world.resource_mut::<ShadowConfig>().filter = ShadowFilter::Hard;
    let points: Vec<Entity> = (0..8)
        .map(|i| spawn_offscreen_point(&mut app, i as f32 * 5.0))
        .collect();
    let area = area_light(
        &mut app,
        Scene {
            shape: Shape::Rect(Vec2::splat(0.4)),
            casts_shadows: true,
            blocker: None,
            filter: ShadowFilter::Hard,
            layered: false,
            yaw: 0.0,
            power: 4000.0,
        },
    );
    shadow_occluder(&mut app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);

    // All 8 cubes are occupied by the 8 point lights; the area light stays lit without a shadow.
    let overflow_lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        overflow_lit[1] >= 128,
        "9th cube-shadow light must stay lit without a shadow: {overflow_lit:?}"
    );
    assert!(
        app.world.resource::<ShadowState>().slots_of(area, 8).is_none(),
        "area light must have no shadow slot while 8 point lights cast"
    );

    // Disabling shadows on one point light frees a cube for the area light on the next frame.
    app.world
        .get_component_mut::<PointLight3D>(points[0])
        .unwrap()
        .set_casts_shadows(false);
    let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        overflow_lit[1] >= shadowed[1].saturating_add(64),
        "area light must cast a shadow once a point light stops casting: \
         overflow_lit={overflow_lit:?}, shadowed={shadowed:?}"
    );
    assert!(
        app.world.resource::<ShadowState>().slots_of(area, 8).is_some(),
        "area light must own a cube after a point light stops casting"
    );
}

#[test]
fn sixteen_spot_lights_and_eight_area_lights_all_cast_shadows_together() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    app.world.resource_mut::<ShadowConfig>().filter = ShadowFilter::Hard;
    for i in 0..15 {
        spawn_offscreen_spot(&mut app, i as f32 * 5.0);
    }
    let spot16 = spawn_light(
        &mut app,
        SpotLight3D::default()
            .with_color(Color::RED)
            .unwrap()
            .with_intensity(4000.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    for i in 0..7 {
        spawn_offscreen_rect(&mut app, i as f32 * 5.0);
    }
    let area8 = area_light(
        &mut app,
        Scene {
            shape: Shape::Disc(0.2),
            casts_shadows: true,
            blocker: None,
            filter: ShadowFilter::Hard,
            layered: false,
            yaw: 0.0,
            power: 4000.0,
        },
    );
    app.world
        .get_component_mut::<DiscLight>(area8)
        .unwrap()
        .set_color(Color::GREEN)
        .unwrap();

    let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        lit[0] >= 128 && lit[1] >= 128,
        "both 16th spot and 8th area light must draw: {lit:?}"
    );
    {
        let state = app.world.resource::<ShadowState>();
        let spot_count = state
            .local_shadows
            .iter()
            .filter(|s| s.kind == acacia_light3d::shadow::LocalShadowKind::Spot)
            .count();
        let cube_indices: std::collections::HashSet<u32> = state
            .local_shadows
            .iter()
            .filter(|s| s.kind == acacia_light3d::shadow::LocalShadowKind::PointFace)
            .map(|s| s.point_cube_index)
            .collect();
        assert_eq!(spot_count, 16, "all 16 spot lights must hold spot shadow layers");
        assert_eq!(cube_indices.len(), 8, "all 8 area lights must hold cube shadow slots");
        assert!(state.slots_of(spot16, 15).is_some());
        assert!(state.slots_of(area8, 23).is_some());
    }

    shadow_occluder(&mut app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
    let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
    assert!(
        lit[0] >= shadowed[0].saturating_add(64) && lit[1] >= shadowed[1].saturating_add(64),
        "16th spot and 8th area light must both shadow the receiver simultaneously: \
         lit={lit:?}, shadowed={shadowed:?}"
    );
}

#[test]
fn packed_four_face_area_emitter_followed_by_second_cube_light_uses_packed_cube_index() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for filter in [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss] {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            face_view(&mut app, camera, 12.0);
            app.world.resource_mut::<ShadowConfig>().filter = filter;
            // 45-degree diagonal rect emitter claims cube 0 with 4 packed slots (0..4)
            // and is surrounded by a blocker so cube 0 stores near depth everywhere.
            let emitter0 = spawn_offscreen_rect(&mut app, 0.0);
            shadow_occluder(&mut app, Vec3::new(1000.0, 1000.0, 1000.0), 4.0);
            // Second cube-shadow light takes cube 1 at packed slot 4 (4 / 6 == 0 != cube 1).
            let emitter1 = area_light(
                &mut app,
                Scene {
                    shape: Shape::Disc(0.2),
                    casts_shadows: true,
                    blocker: None,
                    filter,
                    layered: false,
                    yaw: 0.0,
                    power: 4000.0,
                },
            );
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= 128,
                "{filter:?}: unblocked cube 1 at packed slot 4 must not sample occluded cube 0: {lit:?}"
            );
            {
                let state = app.world.resource::<ShadowState>();
                let slots0 = state.slots_of(emitter0, 0).expect("emitter 0 owns cube 0");
                let slots1 = state.slots_of(emitter1, 1).expect("emitter 1 owns cube 1");
                assert_eq!((slots0.start, slots0.count), (0, 4));
                assert_eq!((slots1.start, slots1.count), (4, 4));
                assert!(
                    state.local_shadows[4..8]
                        .iter()
                        .all(|shadow| shadow.point_cube_index == 1)
                );
            }
            shadow_occluder(&mut app, FACE + Vec3::new(-4.0, 0.0, 4.0), 4.0);
            let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= shadowed[1].saturating_add(64),
                "{filter:?}: blocked cube 1 at packed slot 4 must cast shadows from cube 1: \
                 lit={lit:?}, shadowed={shadowed:?}"
            );
        }
    }
}
