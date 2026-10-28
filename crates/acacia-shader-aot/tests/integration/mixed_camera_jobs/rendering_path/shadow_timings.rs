use acacia_app::{App, FrameExecution};
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::{DirectionalLight3D, ShadowConfig, ShadowFilter, ShadowState};
use acacia_render::{FrameTargetDescriptor, GpuProfiler, ScreenSize};
use glam::{Quat, Vec3};

use super::super::{world_space_app, NO_EXTRA};
use super::{shadow_occluder, white, FACE};

fn scene(gpu: &GpuDevice, contact: bool) -> (App, Entity) {
    let extra = if contact {
        super::super::Extra {
            registries: &[],
            setup: |app| {
                app.add_plugin(acacia_material::AdvancedRenderingPlugin::with_config(
                    acacia_material::AdvancedRenderingConfig {
                        contact_shadows: Some(Default::default()),
                        ..Default::default()
                    },
                ));
            },
        }
    } else {
        NO_EXTRA
    };
    let (mut app, _, camera, _) = world_space_app(gpu, 1, white(), extra);
    let target = FrameTargetDescriptor::game_view(1920, 1080)
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target);
    app.add_resource(ScreenSize {
        width: 1920,
        height: 1080,
    });
    super::face_view(&mut app, camera, 12.0);
    let distance = if contact { 0.2 } else { 4.0 };
    let size = if contact { 0.2 } else { 2.0 };
    shadow_occluder(&mut app, FACE + Vec3::new(-distance, 0.0, distance), size);
    let light = app.world.spawn();
    app.world.add_component(
        light,
        DirectionalLight3D {
            intensity: 2.0,
            casts_shadows: !contact,
            contact_shadows: contact,
            ..Default::default()
        },
    );
    app.world.add_component(
        light,
        GlobalTransform3D {
            rotation: Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4),
            ..Default::default()
        },
    );
    let config = ShadowConfig {
        cascade_count: 4,
        atlas_size: 2048,
        max_distance: 100.0,
        depth_bias: 0.0001,
        filter: ShadowFilter::Pcss,
        ..Default::default()
    };
    super::configure_shadows(&mut app, gpu, config);
    app.world
        .insert_resource(GpuProfiler::new(gpu).expect("GPU timestamps required for timing"));
    (app, light)
}

pub(super) fn frame_times(app: &mut App, gpu: &GpuDevice) -> Vec<(String, f64)> {
    app.run_frame(FrameExecution::UpdateAndRender);
    gpu.poll_wait().expect("frame submission completes");
    let frames = app
        .world
        .resource_mut::<GpuProfiler>()
        .resolve(gpu)
        .unwrap();
    assert!(
        !frames.is_empty(),
        "the output must produce GPU timestamp results"
    );
    frames
        .into_iter()
        .flat_map(|frame| frame.passes)
        .map(|pass| (pass.name, pass.duration_us))
        .collect()
}

pub(super) fn median(values: &mut [f64]) -> f64 {
    assert!(!values.is_empty());
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

#[test]
#[ignore = "GPU performance measurement; run just verify gpu-shadow-timings"]
fn four_cascade_directional_pcss_cost() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, light) = scene(&gpu, false);
    let mut unshadowed = Vec::new();
    let mut shadowed = Vec::new();
    let mut maps = Vec::new();
    // Alternate batches to reduce clock drift; discard each batch's warm-up.
    for _ in 0..3 {
        for enabled in [false, true] {
            app.world
                .get_component_mut::<DirectionalLight3D>(light)
                .unwrap()
                .casts_shadows = enabled;
            for index in 0..24 {
                let passes = frame_times(&mut app, &gpu);
                let lighting = passes
                    .iter()
                    .filter(|(name, _)| name.contains("deferred_lighting"))
                    .map(|(_, us)| us)
                    .sum::<f64>();
                let shadow_maps = passes
                    .iter()
                    .filter(|(name, _)| name.starts_with("shadow_"))
                    .map(|(_, us)| us)
                    .sum::<f64>();
                assert!(lighting > 0.0, "the deferred lighting pass must be timed");
                if enabled {
                    assert_eq!(app.world.resource::<ShadowState>().cascades.len(), 4);
                    assert!(shadow_maps > 0.0, "the cascade passes must be timed");
                }
                if index >= 8 {
                    if enabled {
                        shadowed.push(lighting);
                        maps.push(shadow_maps);
                    } else {
                        unshadowed.push(lighting);
                    }
                }
            }
        }
    }
    let plain_us = median(&mut unshadowed);
    let lit_us = median(&mut shadowed);
    let maps_us = median(&mut maps);
    let cost_us = maps_us + (lit_us - plain_us).max(0.0);
    println!("directional PCSS 1920x1080 1x, 4x1024 cascades, two mesh casters: map_median_us={maps_us:.3}, unshadowed_lighting_median_us={plain_us:.3}, shadowed_lighting_median_us={lit_us:.3}, shadow_cost_median_us={cost_us:.3}");
    assert!(
        cost_us <= 600.0,
        "directional PCSS budget is 600 us, measured median {cost_us:.3} us"
    );
}

#[test]
#[ignore = "GPU performance measurement; run just verify gpu-shadow-timings"]
fn half_resolution_contact_shadow_cost() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, _) = scene(&gpu, true);
    let mut times = Vec::new();
    for index in 0..56 {
        let passes = frame_times(&mut app, &gpu);
        let contact = passes
            .iter()
            .filter(|(name, _)| name == "contact_shadows")
            .map(|(_, us)| us)
            .sum::<f64>();
        assert!(contact > 0.0, "the contact compute pass must be timed");
        if index >= 8 {
            times.push(contact);
        }
    }
    let cost_us = median(&mut times);
    println!("contact shadows 1920x1080 1x, half resolution, 16 steps, one light, two meshes: compute_median_us={cost_us:.3}");
    assert!(
        cost_us <= 250.0,
        "contact shadow budget is 250 us, measured median {cost_us:.3} us"
    );
}

fn area_timing_scene(gpu: &GpuDevice, forward: bool) -> (App, [Entity; 8]) {
    use acacia_light3d::RectLight;
    use acacia_render3d::{Camera3D, Projection};
    use glam::Vec2;

    let extra = if forward {
        super::FORWARD_PLUS
    } else {
        NO_EXTRA
    };
    let (mut app, _, camera, _) = world_space_app(gpu, 1, white(), extra);
    let target = FrameTargetDescriptor::game_view(1920, 1080)
        .with_debug_readback()
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target);
    app.add_resource(ScreenSize {
        width: 1920,
        height: 1080,
    });
    super::face_view(&mut app, camera, 12.0);
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .projection = Projection::Perspective {
        fov_y: std::f32::consts::FRAC_PI_3,
        aspect: 1920.0 / 1080.0,
        near: 0.1,
        far: 1000.0,
    };
    let half_height = 12.0 * (std::f32::consts::FRAC_PI_3 * 0.5).tan();
    let half_width = half_height * 1920.0 / 1080.0;
    assert!(
        half_width < 16.0 && half_height < 16.0,
        "the PBR wall must fill the view"
    );
    let corners = [
        Vec3::new(-half_width, -half_height, 0.0),
        Vec3::new(half_width, -half_height, 0.0),
        Vec3::new(-half_width, half_height, 0.0),
        Vec3::new(half_width, half_height, 0.0),
    ];
    let lights = std::array::from_fn(|index| {
        let light = RectLight {
            intensity: 800.0,
            size: Vec2::new(2.0, 1.0),
            casts_shadows: false,
            contact_shadows: false,
            ..Default::default()
        };
        let transform = GlobalTransform3D {
            position: FACE
                + Vec3::new(
                    index as f32 % 4.0 - 1.5,
                    (index / 4) as f32 * 1.5 - 0.75,
                    6.0,
                ),
            rotation: Quat::from_rotation_y(std::f32::consts::PI),
            ..Default::default()
        };
        // The sphere and emitter half-space are convex; their four corners
        // enclose every point of the planar receiver in this camera's view.
        for corner in corners {
            let delta = FACE + corner - transform.position;
            assert!(delta.length() < light.range());
            assert!(delta.dot(transform.rotation * Vec3::Z) > 0.0);
        }
        let entity = app.world.spawn();
        app.world.add_component(entity, light);
        app.world.add_component(entity, transform);
        entity
    });
    app.world
        .insert_resource(GpuProfiler::new(gpu).expect("GPU timestamps required for timing"));
    (app, lights)
}

fn area_timing_pixels(app: &App, gpu: &GpuDevice) -> Vec<u8> {
    let target = app.world.resource::<acacia_render::FrameTarget>();
    target
        .render_result()
        .expect("timed output must actually render");
    assert_eq!((target.width, target.height), (1920, 1080));
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target.texture).unwrap(),
        target.width,
        target.height,
    ))
}

#[test]
#[ignore = "GPU performance measurement; run just verify gpu-shadow-timings in a quiet window"]
fn eight_screen_covering_rect_lights_cost() {
    use acacia_light3d::RectLight;
    use acacia_material::light_buffer::LightBuffer3D;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for forward in [false, true] {
        let (mut app, lights) = area_timing_scene(&gpu, forward);
        let pass_name = if forward {
            "forward_opaque_pbr"
        } else {
            "deferred_lighting"
        };
        let mut baseline = Vec::new();
        let mut illuminated = Vec::new();
        let mut clusters = Vec::new();
        let mut baseline_pixels = None;
        let mut illuminated_pixels = None;
        for batch in 0..3 {
            for enabled in [false, true] {
                for entity in lights {
                    assert!(app
                        .world
                        .set_component_enabled::<RectLight>(entity, enabled));
                }
                for index in 0..24 {
                    let passes = frame_times(&mut app, &gpu);
                    app.world
                        .resource::<acacia_render::FrameTarget>()
                        .render_result()
                        .expect("timed frame must render");
                    let lighting = passes
                        .iter()
                        .filter(|(name, _)| name == pass_name)
                        .map(|(_, us)| us)
                        .sum::<f64>();
                    let cluster = passes
                        .iter()
                        .filter(|(name, _)| name == "light_clusters")
                        .map(|(_, us)| us)
                        .sum::<f64>();
                    assert!(
                        lighting > 0.0 && cluster > 0.0,
                        "lighting and clusters require timestamps"
                    );
                    assert_eq!(
                        app.world.resource::<LightBuffer3D>().count,
                        if enabled { 8 } else { 0 }
                    );
                    assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
                    if index >= 8 {
                        if enabled {
                            illuminated.push(lighting);
                            clusters.push(cluster);
                        } else {
                            baseline.push(lighting);
                        }
                    }
                }
                // Full-resolution readbacks are outside measured frames. The
                // next batch discards eight warm-up frames after this copy.
                if batch == 0 {
                    if enabled {
                        illuminated_pixels = Some(area_timing_pixels(&app, &gpu));
                    } else {
                        baseline_pixels = Some(area_timing_pixels(&app, &gpu));
                    }
                }
            }
        }
        let baseline_pixels = baseline_pixels.unwrap();
        let illuminated_pixels = illuminated_pixels.unwrap();
        assert_eq!(baseline_pixels.len(), 1920 * 1080 * 4);
        assert_eq!(illuminated_pixels.len(), baseline_pixels.len());
        for (plain, lit) in baseline_pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(illuminated_pixels.as_chunks::<4>().0)
        {
            assert_eq!(lit[3], 255);
            assert!(
                u16::from(lit[1]) >= u16::from(plain[1]) + 16,
                "eight actual lights must illuminate every receiver pixel: {plain:?} to {lit:?}"
            );
        }
        let baseline_us = median(&mut baseline);
        let lighting_us = median(&mut illuminated);
        let clusters_us = median(&mut clusters);
        let incremental_us = lighting_us - baseline_us;
        println!("eight rects 1920x1080 1x scale1, full-screen PBR wall, eight 2x1m 800lm emitters, maps/contact off, path={pass_name}: baseline_median_us={baseline_us:.3}, eight_light_median_us={lighting_us:.3}, incremental_median_us={incremental_us:.3}, cluster_median_us={clusters_us:.3}");
        // The absolute pass bound includes fixed work; the separate baseline
        // delta isolates the additional cost of these eight area lights.
        assert!(
            lighting_us <= 400.0,
            "eight rect budget is400us, measured {lighting_us:.3}us on {pass_name}"
        );
    }
}
