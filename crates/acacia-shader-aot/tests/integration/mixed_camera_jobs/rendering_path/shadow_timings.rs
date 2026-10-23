use acacia_app::{App, FrameExecution};
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, TextureStore};
use acacia_light3d::shadow::ShadowUniformBuffer;
use acacia_light3d::{DirectionalLight3D, ShadowConfig, ShadowFilter, ShadowState};
use acacia_material::ShadowDepthPipelineRes;
use acacia_render::{FrameTargetDescriptor, GpuProfiler, ScreenSize};
use acacia_shader::ShaderVariantCache;
use glam::{Quat, Vec3};

use super::super::{world_space_app, NO_EXTRA};
use super::{shadow_occluder, white, FACE};

fn scene(gpu: &GpuDevice, contact: bool) -> (App, Entity) {
    let extra = if contact {
        super::super::Extra {
            registries: super::POST3D,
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
    let model_layout = app
        .world
        .resource::<ShadowDepthPipelineRes>()
        .model_bg_layout;
    let shaders = app.world.resource::<ShaderVariantCache>().library().clone();
    let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
    let pipeline = ShadowDepthPipelineRes::new(
        gpu,
        &shaders,
        &mut buffers,
        &app.world.resource::<BindGroupStore>(),
        model_layout,
        &config,
    )
    .unwrap();
    app.world.insert_resource(ShadowUniformBuffer {
        buffer: pipeline.shadow_uniform_buffer,
    });
    app.world.insert_resource(pipeline);
    app.world.insert_resource(buffers);
    app.world.insert_resource(config);
    app.world
        .insert_resource(GpuProfiler::new(gpu).expect("GPU timestamps required for timing"));
    (app, light)
}

fn frame_times(app: &mut App, gpu: &GpuDevice) -> Vec<(String, f64)> {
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

fn median(values: &mut [f64]) -> f64 {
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
