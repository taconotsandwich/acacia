use super::*;
use acacia_core::Color;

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
        .imported_texture("shadow_spot_array")
        .expect("output imports frame-owned map")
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
            config.depth_bias = 0.0001;
            app.world.resource_mut::<ShadowDepthPipelineRes>().spot_pipeline = None;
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
                    }),
            );
            app.world.add_component(
                primary,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(Vec3::splat(1000.0))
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
                names.iter().filter(|name| name.starts_with("shadow_")).count(),
                1,
                "one area map is drawn for the frame's views: {names:?}"
            );
            assert_eq!(
                names.iter().filter(|name| name.starts_with("cull_shadow_")).count(),
                1,
                "one GPU cull feeds that area map: {names:?}"
            );
            assert_eq!(frame.imported_texture("shadow_spot_array"), Some(handle));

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
            assert_eq!((slots.start, slots.count), (0, 1));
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
            .with_local_position(FACE + Vec3::new(-8.0, 0.0, 8.0))
            .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4))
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
fn check_slots(app: &App, gpu: &GpuDevice, entities: &[(Entity, f32)]) {
    let lights = uploaded_lights(app, gpu);
    assert_eq!(lights.len(), entities.len());
    let state = app.world.resource::<ShadowState>();
    assert_eq!(
        state.local_shadows.len(),
        22,
        "six point faces and sixteen projected layers"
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
                if map.kind == acacia_light3d::shadow::LocalShadowKind::Spot {
                    assert!(map.spot_array_index < acacia_light3d::shadow::MAX_SPOT_SHADOWS);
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
fn area_slots_share_the_local_budget_and_keep_uploaded_light_indices_on_overflow_and_reuse() {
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
    let mut spots = Vec::new();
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
        spots.push(entity);
    }
    for index in 0..7 {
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
    for index in 0..8 {
        let marker = (11.0 + index as f32) / 32.0;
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
    check_slots(&app, &gpu, &entities);
    let last = *discs.last().unwrap();
    assert!(
        app.world.resource::<ShadowState>().slots_of(last, 17).is_none(),
        "projected overflow remains unshadowed"
    );
    let handle = map_handle(&app);
    app.world
        .get_component_mut::<SpotLight3D>(spots[0])
        .unwrap()
        .set_casts_shadows(false);
    render(&mut app, &target, &gpu);
    check_slots(&app, &gpu, &entities);
    assert!(
        app.world.resource::<ShadowState>().slots_of(last, 17).is_some(),
        "freed projected layer is reused"
    );
    assert!(app.world.resource::<ShadowState>().slots_of(spots[0], 1).is_none());
    assert_eq!(map_handle(&app), handle);
}
