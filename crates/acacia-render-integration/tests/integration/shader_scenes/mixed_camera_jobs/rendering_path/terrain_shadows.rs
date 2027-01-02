//! Terrain contributes to the same maps sampled by mesh receivers.
use super::*;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};
use acacia_light3d::ShadowState;
use acacia_light3d::shadow::{LocalShadowKind, POINT_SHADOW_FACE_COUNT};
use acacia_render::FrameTarget;
use glam::Vec2;

use super::super::terrain::{TERRAIN_REGISTRIES, add_terrain};

const ABOVE: Extra = Extra {
    registries: TERRAIN_REGISTRIES,
    setup: |app| add_terrain(app, 64, &[(Vec2::ZERO, (5.0, 7.0))]),
};
const BELOW: Extra = Extra {
    registries: TERRAIN_REGISTRIES,
    setup: |app| add_terrain(app, 64, &[(Vec2::ZERO, (-7.0, -5.0))]),
};

#[derive(Clone, Copy, Debug)]
enum Map {
    Directional { array: bool },
    Point { layered: bool },
    Spot { layered: bool },
}

impl Map {
    fn local(self) -> bool {
        !matches!(self, Self::Directional { .. })
    }
}

fn device_without_multiview() -> GpuDevice {
    let mut config = acacia_gpu::test_helpers::gpu_test_graphics_config();
    config
        .requirements
        .optional_features
        .remove(acacia_rhi::GraphicsFeatures::MULTIVIEW);
    let gpu = GpuDevice::new_with_config(&config)
        .and_then(acacia_gpu::test_helpers::validate_gpu_test_adapter)
        .expect("the test adapter opens a device without optional multiview")
        .with_pipeline_waiting(true);
    assert!(!gpu.supports_multiview());
    gpu
}

fn scene(gpu: &GpuDevice, map: Map, terrain: Extra) -> (App, FrameTarget, acacia_core::Entity) {
    let (mut app, target, camera, _) = world_space_app(gpu, 1, white(), terrain);
    face_view(&mut app, camera, 120.0);
    let light = match map {
        Map::Directional { array } => {
            assert_eq!(
                gpu.supports_multiview() && gpu.max_multiview_view_count() >= 4,
                array,
                "the requested device must select the intended directional path"
            );
            let mut config = app.world.resource::<acacia_light3d::ShadowConfig>().clone();
            config.cascade_count = 4;
            super::configure_shadows(&mut app, gpu, config);
            assert_eq!(
                app.world
                    .resource::<acacia_material::ShadowDepthPipelineRes>()
                    .cascade_count,
                4
            );
            assert_eq!(
                app.world
                    .resource::<acacia_material::ShadowDepthPipelineRes>()
                    .cascade_pipeline
                    .is_some(),
                array
            );
            let light = app.world.spawn();
            app.world.add_component(
                light,
                DirectionalLight3D::default()
                    .with_intensity(2.0)
                    .unwrap()
                    .with_casts_shadows(true),
            );
            app.world.add_component(
                light,
                acacia_ecs::Transform3D::identity()
                    .with_local_rotation(
                        Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.0, -1.0, -1.0).normalize()).to_script(),
                    )
                    .to_world(),
            );
            light
        }
        Map::Point { layered } | Map::Spot { layered } => {
            let spot = matches!(map, Map::Spot { .. });
            // Real preceding lights reserve a nonzero cube or spot layer.
            for _ in 0..if spot { 2 } else { 1 } {
                let dummy = occlusion::local_shadow_scene(&mut app, spot, false, layered, 0.0);
                let mut wt = app.world.get_component_mut::<WorldTransform3D>(dummy).unwrap();
                *wt = acacia_ecs::engine::world_transform_3d(
                    Vec3::splat(10000.0),
                    wt.rotation().to_glam(),
                    wt.scale().to_glam(),
                );
                if spot {
                    app.world
                        .get_component_mut::<acacia_light3d::SpotLight3D>(dummy)
                        .unwrap()
                        .set_intensity(0.0)
                        .unwrap();
                } else {
                    app.world
                        .get_component_mut::<PointLight3D>(dummy)
                        .unwrap()
                        .set_intensity(0.0)
                        .unwrap();
                }
            }
            let light = occlusion::local_shadow_scene(&mut app, spot, false, layered, 0.0);
            *app.world.get_component_mut::<WorldTransform3D>(light).unwrap() = acacia_ecs::Transform3D::identity()
                .with_local_position((FACE + Vec3::new(-8.0, 12.0, 8.0)).to_script())
                .with_local_rotation(
                    Quat::from_rotation_arc(Vec3::Z, Vec3::new(8.0, -12.0, -8.0).normalize()).to_script(),
                )
                .to_world();
            if spot {
                app.world
                    .get_component_mut::<acacia_light3d::SpotLight3D>(light)
                    .unwrap()
                    .set_intensity(16000.0)
                    .unwrap();
            } else {
                app.world
                    .get_component_mut::<PointLight3D>(light)
                    .unwrap()
                    .set_intensity(16000.0)
                    .unwrap();
            }
            let primary = app.world.spawn();
            app.world.add_component(
                primary,
                Camera3D::default()
                    .with_priority(10)
                    .with_viewport(acacia_render::camera::CameraViewport {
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
            light
        }
    };
    (app, target, light)
}

fn sample(app: &mut App, target: &FrameTarget, gpu: &GpuDevice, map: Map, light: acacia_core::Entity) -> [u8; 4] {
    app.run_frame(FrameExecution::UpdateAndRender);
    target.render_result().expect("the shadow control renders an output");
    let pixels = super::super::read_frame(app, target, gpu);
    if let Map::Directional { array } = map {
        let support = app.world.resource::<acacia_render::MultiviewSupport>().0;
        assert_eq!(support >= 4, array);
        let graph = app.world.resource::<acacia_render::engine::RhiRenderGraph>();
        assert_eq!(graph.has_resource("shadow_cascades"), array);
        let passes = acacia_render::debug::pass_names(&graph);
        assert_eq!(passes.contains(&"shadow_cascades"), array);
        assert!(passes.contains(&"shadow_csm"));
        assert_eq!(app.world.resource::<ShadowState>().cascades.len(), 4);
    }
    if map.local() {
        let position = app.world.get_component::<WorldTransform3D>(light).unwrap().position();
        let light_index = {
            let lights = app.world.resource::<acacia_material::LightBuffer3D>();
            let buffers = app.world.resource::<acacia_gpu::BufferStore>();
            let buffer = buffers.get(lights.buffer).unwrap();
            let record_size = std::mem::size_of::<acacia_material::GpuLight3D>();
            let end = 16 + u64::from(lights.count) * record_size as u64;
            let bytes = pollster::block_on(gpu.read_buffer(buffer, 16..end, None)).unwrap();
            assert_eq!(bytes.len(), lights.count as usize * record_size);
            let kind = match map {
                Map::Point { .. } => 1.0,
                Map::Spot { .. } => 2.0,
                Map::Directional { .. } => unreachable!(),
            };
            let matching: Vec<_> = bytes
                .as_chunks::<{ std::mem::size_of::<acacia_material::GpuLight3D>() }>()
                .0
                .iter()
                .enumerate()
                .filter_map(|(index, bytes)| {
                    let record: acacia_material::GpuLight3D = bytemuck::pod_read_unaligned(bytes);
                    (record.direction_type[3] == kind && record.position_range[..3] == position.to_array())
                        .then_some(index as u32)
                })
                .collect();
            assert_eq!(matching.len(), 1, "the actual local light is uploaded once");
            matching[0]
        };
        let state = app.world.resource::<ShadowState>();
        let slots = state
            .slots_of(light, light_index)
            .expect("the actual local light owns shadow slots");
        let shadows = &state.local_shadows[slots.start as usize..(slots.start + slots.count) as usize];
        assert!(shadows.iter().all(|shadow| shadow.world_position == position.to_glam()));
        match map {
            Map::Point { .. } => {
                assert_eq!(slots.count, POINT_SHADOW_FACE_COUNT);
                assert!(
                    shadows
                        .iter()
                        .all(|shadow| shadow.kind == LocalShadowKind::PointFace && shadow.point_cube_index > 0)
                );
                assert_eq!(
                    shadows.iter().map(|shadow| shadow.face_index).collect::<Vec<_>>(),
                    (0..POINT_SHADOW_FACE_COUNT).collect::<Vec<_>>()
                );
            }
            Map::Spot { .. } => {
                assert_eq!(slots.count, 1);
                assert_eq!(shadows[0].kind, LocalShadowKind::Spot);
                assert!(shadows[0].spot_array_index > 0);
            }
            Map::Directional { .. } => unreachable!(),
        }
        let visible = app.world.resource::<acacia_material::DrawLists>();
        assert!(
            visible.gbuffer.is_empty()
                && visible.forward_pbr.is_empty()
                && visible.transmissive.is_empty()
                && visible.authored_opaque.is_empty()
                && visible.transparent.is_empty(),
            "the far primary must retain its own empty visible draw lists"
        );
    }
    pixel(&pixels, SIZE / 2)
}

fn terrain_shadows(app: &mut App, enabled: bool) {
    app.world
        .resource_mut::<AcaciaRenderer>()
        .set_feature_enabled("acacia::terrain_shadow", enabled);
}

fn casts(gpu: &GpuDevice, map: Map) {
    let (mut app, target, light) = scene(gpu, map, ABOVE);
    terrain_shadows(&mut app, false);
    let lit = sample(&mut app, &target, gpu, map, light);
    assert!(lit[1] >= 128 && lit[3] == 255, "{map:?}: positive receiver {lit:?}");
    terrain_shadows(&mut app, true);
    let shadowed = sample(&mut app, &target, gpu, map, light);
    assert!(
        lit[1] >= shadowed[1].saturating_add(64),
        "{map:?}: terrain must shadow the receiver: {lit:?} -> {shadowed:?}"
    );
    terrain_shadows(&mut app, false);
    let restored = sample(&mut app, &target, gpu, map, light);
    assert!(
        lit.iter().zip(restored).all(|(a, b)| a.abs_diff(b) <= 8),
        "{map:?}: removing only terrain contribution restores light: {lit:?} -> {restored:?}"
    );
}

#[test]
fn terrain_casts_into_shared_directional_atlas() {
    let Some(_gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let atlas_gpu = device_without_multiview();
    casts(&atlas_gpu, Map::Directional { array: false });
}

#[test]
fn terrain_casts_into_nonzero_local_maps_outside_the_primary_view() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for layered in [false, true] {
        casts(&gpu, Map::Point { layered });
        casts(&gpu, Map::Spot { layered });
    }
}

fn retains_mesh(gpu: &GpuDevice, map: Map) {
    let (mut app, target, light) = scene(gpu, map, BELOW);
    terrain_shadows(&mut app, false);
    let lit = sample(&mut app, &target, gpu, map, light);
    assert!(lit[1] >= 128 && lit[3] == 255, "{map:?}: positive receiver {lit:?}");
    let offset = if map.local() {
        Vec3::new(-4.0, 6.0, 4.0)
    } else {
        Vec3::new(0.0, 6.0, 6.0)
    };
    shadow_occluder(&mut app, FACE + offset, 4.0);
    let mesh_shadow = sample(&mut app, &target, gpu, map, light);
    assert!(
        lit[1] >= mesh_shadow[1].saturating_add(64),
        "{map:?}: positive mesh shadow: {lit:?} -> {mesh_shadow:?}"
    );
    terrain_shadows(&mut app, true);
    let combined = sample(&mut app, &target, gpu, map, light);
    assert!(
        combined.iter().zip(mesh_shadow).all(|(a, b)| a.abs_diff(b) <= 8),
        "{map:?}: terrain below the receiver must preserve mesh depth: {mesh_shadow:?} -> {combined:?}"
    );
}

#[test]
fn terrain_contribution_preserves_existing_mesh_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let atlas_gpu = device_without_multiview();
    retains_mesh(&atlas_gpu, Map::Directional { array: false });
    for map in [Map::Point { layered: false }, Map::Spot { layered: false }] {
        retains_mesh(&gpu, map);
    }
}

#[test]
#[cfg(not(target_os = "macos"))]
fn terrain_casts_and_preserves_mesh_depth_in_directional_array() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let map = Map::Directional { array: true };
    casts(&gpu, map);
    retains_mesh(&gpu, map);
}

#[test]
fn terrain_shadow_pass_applies_per_light_slope_bias_for_sun_and_spot() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut large_slope = acacia_light3d::ShadowBias::default();
    large_slope.depth = 0.005;
    large_slope.slope = 1_000_000.0;
    large_slope.normal = 0.0;

    let atlas_gpu = device_without_multiview();
    let mut cases: Vec<(&GpuDevice, Map)> = vec![
        (&gpu, Map::Spot { layered: false }),
        (&atlas_gpu, Map::Directional { array: false }),
    ];
    if gpu.supports_multiview() && gpu.max_multiview_view_count() >= 4 {
        cases.push((&gpu, Map::Directional { array: true }));
    }

    for (device, map) in cases {
        let (mut app, target, light) = scene(device, map, ABOVE);
        // Hard filtering does not read slope_bias in the receiver shader, so only
        // the terrain shadow depth pipeline's hardware DepthBiasState observes it.
        app.world.resource_mut::<acacia_light3d::ShadowConfig>().filter = acacia_light3d::ShadowFilter::Hard;

        terrain_shadows(&mut app, false);
        let lit = sample(&mut app, &target, device, map, light);
        assert!(lit[1] >= 128 && lit[3] == 255, "{map:?}: positive receiver {lit:?}");

        terrain_shadows(&mut app, true);
        let shadowed = sample(&mut app, &target, device, map, light);
        assert!(
            lit[1] >= shadowed[1].saturating_add(64),
            "{map:?}: default terrain bias must shadow receiver: {lit:?} -> {shadowed:?}"
        );

        match map {
            Map::Directional { .. } => {
                app.world
                    .get_component_mut::<DirectionalLight3D>(light)
                    .unwrap()
                    .set_shadow_bias(Some(large_slope))
                    .unwrap();
            }
            Map::Spot { .. } => {
                app.world
                    .get_component_mut::<acacia_light3d::SpotLight3D>(light)
                    .unwrap()
                    .set_shadow_bias(Some(large_slope))
                    .unwrap();
            }
            Map::Point { .. } => unreachable!(),
        }
        let biased = sample(&mut app, &target, device, map, light);
        assert!(
            biased[1] >= shadowed[1].saturating_add(64),
            "{map:?}: per-light slope bias must reach terrain shadow pass and push terrain depth past receiver: \
             shadowed={shadowed:?}, biased={biased:?}"
        );
    }
}

#[test]
fn terrain_casts_into_four_face_area_emitter_and_following_cube_light() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for layered in [false, true] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), ABOVE);
        face_view(&mut app, camera, 120.0);
        if layered {
            app.world
                .resource_mut::<acacia_material::ShadowDepthPipelineRes>()
                .point_cube_pipeline = None;
        }
        // First 4-face diagonal rect emitter takes cube 0 (slots 0..4).
        let dummy = app.world.spawn();
        app.world.add_component(
            dummy,
            acacia_light3d::RectLight::default()
                .with_intensity(0.0)
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            dummy,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::splat(10000.0))
                .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
                .to_world(),
        );
        // Second area light takes cube 1 starting at packed slot 4 (4 / 6 == 0 != cube 1).
        let area = app.world.spawn();
        app.world.add_component(
            area,
            acacia_light3d::RectLight::default()
                .with_intensity(60_000.0)
                .unwrap()
                .with_size(Vector2::splat(0.4))
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            area,
            acacia_ecs::Transform3D::identity()
                .with_local_position((FACE + Vec3::new(-8.0, 12.0, 8.0)).to_script())
                .with_local_rotation(
                    Quat::from_rotation_arc(Vec3::Z, Vec3::new(8.0, -12.0, -8.0).normalize()).to_script(),
                )
                .to_world(),
        );

        terrain_shadows(&mut app, false);
        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(lit[1] >= 128 && lit[3] == 255, "layered={layered}: lit={lit:?}");
        {
            let state = app.world.resource::<ShadowState>();
            let dummy_slots = state.slots_of(dummy, 0).expect("dummy owns cube 0");
            let area_slots = state.slots_of(area, 1).expect("second area light owns cube 1");
            assert_eq!((dummy_slots.start, dummy_slots.count), (0, 4));
            assert_eq!(area_slots.start, 4);
            let cube1 = &state.local_shadows[area_slots.start as usize..(area_slots.start + area_slots.count) as usize];
            assert!(cube1.iter().all(|s| s.point_cube_index == 1));
        }

        terrain_shadows(&mut app, true);
        let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            lit[1] >= shadowed[1].saturating_add(64),
            "layered={layered}: terrain must shadow packed cube 1 at slot 4: lit={lit:?}, shadowed={shadowed:?}"
        );
    }
}
