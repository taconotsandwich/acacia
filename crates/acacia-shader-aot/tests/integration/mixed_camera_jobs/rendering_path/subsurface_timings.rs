use acacia_app::App;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::DirectionalLight3D;
use acacia_material::{DiffusionProfile, DiffusionProfileTable, PbrMaterial};
use acacia_render::camera::ExposureMode;
use acacia_render::{FrameTargetDescriptor, GpuProfiler, RenderPipeline, ScreenSize};
use acacia_render3d::{Camera3D, MeshRenderer3D, Projection};
use glam::Vec3;

use super::super::{loaded, world_space_app, NO_EXTRA};
use super::shadow_timings::{frame_times, median};

mod coverage;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const COVERED: usize = (WIDTH * HEIGHT * 3 / 10) as usize;
const DISTANCE: f32 = 0.0025;

fn scene(gpu: &GpuDevice) -> App {
    let material = PbrMaterial {
        base_color: [0.5, 0.5, 0.5, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        diffusion_profile: Some(loaded(DiffusionProfile {
            scatter_color: Vec3::new(1.0, 0.4, 0.15),
            scatter_distance: DISTANCE,
            ..Default::default()
        })),
        subsurface_mask: 1.0,
        ..Default::default()
    };
    let (mut app, _, camera, sprite) = world_space_app(gpu, 1, material, NO_EXTRA);
    assert!(app.world.despawn(sprite));
    let meshes: Vec<_> = app
        .world
        .entities()
        .filter(|&e| app.world.get_component::<MeshRenderer3D>(e).is_some())
        .collect();
    assert_eq!(meshes.len(), 1);
    *app.world
        .get_component_mut::<GlobalTransform3D>(meshes[0])
        .unwrap() = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, 4.0),
        // Orthographic width is 32/9 m: this strip spans exactly 576 pixels.
        scale: Vec3::new(16.0 / 15.0, 4.0, 2.0),
        ..Default::default()
    };
    *app.world
        .get_component_mut::<GlobalTransform3D>(camera)
        .unwrap() = GlobalTransform3D::default();
    let view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
    view.projection = Projection::Orthographic {
        left: -16.0 / 9.0,
        right: 16.0 / 9.0,
        bottom: -1.0,
        top: 1.0,
        near: 0.1,
        far: 10.0,
    };
    view.exposure.mode = Some(ExposureMode::Fixed);
    view.exposure.ev100 = 11.0;
    view.clear_color = [0.0, 0.0, 0.0, 1.0];
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target);
    app.add_resource(ScreenSize {
        width: WIDTH,
        height: HEIGHT,
    });
    let light = app.world.spawn();
    app.world.add_component(
        light,
        DirectionalLight3D {
            intensity: 10_000.0,
            casts_shadows: false,
            ..Default::default()
        },
    );
    app.world.add_component(light, GlobalTransform3D::default());
    super::author(&mut app, 2, &["acacia::subsurface"]);
    app
}

#[test]
#[ignore = "GPU performance measurement; run just verify gpu-subsurface-timings"]
fn burley_diffusion_1080p_thirty_percent_cost() {
    assert_eq!(
        std::env::var("ACACIA_GPU_TEST_ADAPTER").as_deref(),
        Ok("hardware"),
        "the performance fixture requires the hardware adapter policy"
    );
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = scene(&gpu);
    coverage::assert_thirty_percent(&mut app, &gpu);
    let expected = [DISTANCE, DISTANCE * 0.4, DISTANCE * 0.15];
    assert!(app
        .world
        .resource::<DiffusionProfileTable>()
        .gpu_profiles()
        .iter()
        .any(|profile| profile.scatter[..3] == expected));
    app.world
        .insert_resource(GpuProfiler::new(&gpu).expect("GPU timestamps required for timing"));
    let mut plain = Vec::new();
    let mut split = Vec::new();
    let mut gather = Vec::new();
    for _ in 0..3 {
        for enabled in [false, true] {
            assert!(app
                .world
                .resource_mut::<RenderPipeline>()
                .set_feature_enabled("acacia::subsurface", enabled));
            for index in 0..24 {
                let passes = frame_times(&mut app, &gpu);
                assert!(
                    !passes
                        .iter()
                        .any(|(name, _)| name == "subsurface_timing_coverage"),
                    "coverage instrumentation must be absent from timed frames"
                );
                let lighting: Vec<_> = passes
                    .iter()
                    .filter(|(name, _)| name.contains("deferred_lighting"))
                    .collect();
                let scattering: Vec<_> = passes
                    .iter()
                    .filter(|(name, _)| name == "subsurface")
                    .collect();
                assert_eq!(lighting.len(), 1, "one full-resolution deferred output");
                assert_eq!(scattering.len(), usize::from(enabled));
                let lighting_us = lighting[0].1;
                assert!(lighting_us.is_finite() && lighting_us > 0.0);
                if enabled {
                    let gather_us = scattering[0].1;
                    assert!(gather_us.is_finite() && gather_us > 0.0);
                    if index >= 8 {
                        split.push(lighting_us);
                        gather.push(gather_us);
                    }
                } else if index >= 8 {
                    plain.push(lighting_us);
                }
            }
        }
    }
    assert_eq!([plain.len(), split.len(), gather.len()], [48; 3]);
    assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
    let plain_us = median(&mut plain);
    let split_us = median(&mut split);
    let gather_us = median(&mut gather);
    let added_us = gather_us + (split_us - plain_us).max(0.0);
    println!("Burley SSS 1920x1080 1x, coverage={COVERED}/{}, no temporal accumulation, d_rgb_m={expected:?}, measured_frames_per_state=48: gather_median_us={gather_us:.3}, ordinary_lighting_median_us={plain_us:.3}, split_lighting_median_us={split_us:.3}, added_sss_median_us={added_us:.3}", WIDTH * HEIGHT);
    assert!(
        added_us <= 500.0,
        "SSS budget is 500 us, measured {added_us:.3} us"
    );
}
