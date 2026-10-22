//! The lights of a 3D scene reach the GPU light buffer the same way whatever
//! the frame's shadow setup is.

use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{BufferStore, GpuDevice, TextureStore};
use acacia_light3d::{
    luminous_intensity, DirectionalLight3D, PointLight3D, ShadowConfig, SpotLight3D,
};
use acacia_material::{ForwardPlusLightingFeature, GpuLight3D, LightBuffer3D};
use acacia_render::{FrameTargetDescriptor, RenderPipeline, ScreenSize};
use acacia_render3d::Camera3D;
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use glam::{Quat, Vec3};

use super::render2d_frame::{shader_backend, SIZE};

#[derive(Default)]
struct OutputShadows(Vec<(acacia_core::Entity, acacia_light3d::shadow::ShadowBuffer)>);
impl acacia_ecs::Resource for OutputShadows {}

fn record_output_shadows(world: &mut acacia_ecs::World) {
    use acacia_light3d::shadow::{ShadowBuffer, ShadowState, ShadowUniformBuffer};
    let camera = world
        .resource::<acacia_render::CurrentRenderCamera>()
        .entity
        .unwrap();
    let uploaded = {
        let gpu = world.resource::<GpuDevice>();
        let buffers = world.resource::<BufferStore>();
        let handle = world.resource::<ShadowUniformBuffer>().buffer;
        let bytes = pollster::block_on(gpu.read_buffer(
            buffers.get(handle).unwrap(),
            0..std::mem::size_of::<ShadowBuffer>() as u64,
            None,
        ))
        .unwrap();
        let uploaded: ShadowBuffer = bytemuck::pod_read_unaligned(&bytes);
        let state = world.resource::<ShadowState>();
        assert_eq!(uploaded.cascade_count as usize, state.cascades.len());
        for (index, cascade) in state.cascades.iter().enumerate() {
            assert_eq!(
                uploaded.light_vp[index],
                cascade.view_proj.to_cols_array_2d()
            );
            assert_eq!(uploaded.split_depths[index], cascade.split_depth);
        }
        uploaded
    };
    world
        .resource_mut::<OutputShadows>()
        .0
        .push((camera, uploaded));
}

#[test]
fn shadow_cascades_are_fitted_and_uploaded_for_each_camera_output() {
    use acacia_gpu::api::BufferUsages;
    use acacia_light3d::shadow::{ShadowBuffer, ShadowUniformBuffer};
    use acacia_render3d::Projection;
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    let mut cameras = Vec::new();
    app.world
        .query_each::<(acacia_core::Entity, &Camera3D), acacia_ecs::Active, ()>(|(entity, _)| {
            cameras.push(entity)
        });
    let first = cameras[0];
    app.world.add_component(
        first,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: 0.6,
                aspect: 1.0,
                near: 0.2,
                far: 30.0,
            },
            ..Default::default()
        },
    );
    app.world.add_component(
        first,
        GlobalTransform3D {
            position: Vec3::new(-40.0, 2.0, 10.0),
            ..Default::default()
        },
    );
    let second = app.world.spawn();
    app.world.add_component(
        second,
        Camera3D {
            projection: Projection::Orthographic {
                left: -8.0,
                right: 8.0,
                bottom: -5.0,
                top: 5.0,
                near: 0.5,
                far: 70.0,
            },
            priority: 10,
            ..Default::default()
        },
    );
    app.world.add_component(
        second,
        GlobalTransform3D {
            position: Vec3::new(70.0, 10.0, 20.0),
            ..Default::default()
        },
    );
    app.world.resource_mut::<ShadowConfig>().max_distance = 100.0;

    // Readback instrumentation keeps the production uniform layout and adds a copy source.
    let buffer = app.world.resource_mut::<BufferStore>().create(
        &gpu,
        &acacia_gpu::BufferDescriptor {
            label: "per_output_shadow_readback",
            size: std::mem::size_of::<ShadowBuffer>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        },
    );
    app.world
        .resource_mut::<acacia_material::ShadowDepthPipelineRes>()
        .shadow_uniform_buffer = buffer;
    app.world.resource_mut::<ShadowUniformBuffer>().buffer = buffer;
    app.add_resource(OutputShadows::default());
    if app
        .world
        .get_resource::<acacia_render::RenderOutputPreparers>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderOutputPreparers::default());
    }
    app.world
        .resource_mut::<acacia_render::RenderOutputPreparers>()
        .register(&[], record_output_shadows);
    app.run_frame(FrameExecution::UpdateAndRender);

    let outputs = app.world.resource::<OutputShadows>();
    assert_eq!(outputs.0.len(), 2);
    for ((entity, uploaded), (expected, far)) in
        outputs.0.iter().zip([(first, 30.0), (second, 70.0)])
    {
        assert_eq!(*entity, expected);
        let last = uploaded.cascade_count as usize - 1;
        assert!(
            (uploaded.split_depths[last] - far).abs() < 1e-4,
            "each output uses its own far clip: got {}, expected {far}",
            uploaded.split_depths[last]
        );
        let camera = app.world.get_component::<Camera3D>(*entity).unwrap();
        let transform = app
            .world
            .get_component::<GlobalTransform3D>(*entity)
            .unwrap();
        let inverse = (camera.projection_matrix() * camera.view_matrix(&transform)).inverse();
        let light = glam::Mat4::from_cols_array_2d(&uploaded.light_vp[last]);
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                let corner = inverse.project_point3(Vec3::new(x, y, 1.0));
                let clip = light.project_point3(corner);
                assert!(
                    clip.x.abs() <= 1.01
                        && clip.y.abs() <= 1.01
                        && (-0.01..=1.01).contains(&clip.z),
                    "the output's far corners lie inside its final cascade: {clip:?}"
                );
            }
        }
    }
    assert_ne!(outputs.0[0].1.light_vp, outputs.0[1].1.light_vp);
}

/// Luminous power of the scene's point light, in lumens.
const POINT_POWER: f32 = 800.0;

/// The six faces a shadowed point light renders.
const POINT_SHADOW_FACES: f32 = 6.0;

/// A 3D app drawing into a 64x64 game view, with one camera, one directional
/// light and one point light.
fn lit_app(gpu: &GpuDevice, casts_shadows: bool) -> App {
    let registries = [
        (
            "acacia-material",
            acacia_material::shader_registry::SHADER_VARIANT_SETS,
        ),
        (
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-render",
            acacia_render::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-post",
            acacia_post::shader_registry::SHARED_VARIANT_SETS,
        ),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap());
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.add_plugin(acacia_material::PbrPlugin);
    app.add_plugin(acacia_line::LinePlugin);
    app.add_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target);

    let camera = app.world.spawn();
    app.world.add_component(camera, Camera3D::default());
    app.world.add_component(
        camera,
        GlobalTransform3D {
            position: Vec3::new(0.0, 2.0, 10.0),
            ..Default::default()
        },
    );

    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D {
            color: Vec3::ONE,
            intensity: 3.0,
            casts_shadows,
            ..Default::default()
        },
    );
    app.world.add_component(
        sun,
        GlobalTransform3D {
            rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ..Default::default()
        },
    );

    let lamp = app.world.spawn();
    app.world.add_component(
        lamp,
        PointLight3D {
            color: Vec3::ONE,
            intensity: POINT_POWER,
            range: 10.0,
            casts_shadows,
            ..Default::default()
        },
    );
    app.world.add_component(
        lamp,
        GlobalTransform3D {
            position: Vec3::new(1.0, 3.0, 0.0),
            ..Default::default()
        },
    );
    app
}

/// Run one frame and read back the lights it uploaded.
fn uploaded_lights(app: &mut App, gpu: &GpuDevice) -> Vec<GpuLight3D> {
    app.run_frame(FrameExecution::UpdateAndRender);
    let (handle, count) = {
        let lights = app.world.resource::<LightBuffer3D>();
        (lights.buffer, lights.count as usize)
    };
    let record = std::mem::size_of::<GpuLight3D>();
    let buffers = app.world.resource::<BufferStore>();
    let buffer = buffers.get(handle).expect("the light buffer exists");
    // The light records follow the buffer's 16-byte count header.
    let bytes = pollster::block_on(gpu.read_buffer(buffer, 16..16 + (count * record) as u64, None))
        .expect("the uploaded lights can be read back");
    bytes
        .chunks_exact(record)
        .map(bytemuck::pod_read_unaligned::<GpuLight3D>)
        .collect()
}

/// The uploaded light of the given type (0 directional, 1 point).
fn light_of_type(lights: &[GpuLight3D], light_type: f32) -> GpuLight3D {
    *lights
        .iter()
        .find(|light| light.direction_type[3] == light_type)
        .unwrap_or_else(|| {
            let types: Vec<f32> = lights.iter().map(|light| light.direction_type[3]).collect();
            panic!("no light of type {light_type} among the uploaded types {types:?}")
        })
}

#[test]
fn scene_lights_reach_the_gpu_without_a_shadow_config() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    // A render pipeline without shadows drops the config and keeps the
    // shadow depth pipeline.
    app.world.remove_resource::<ShadowConfig>();

    let lights = uploaded_lights(&mut app, &gpu);

    assert_eq!(lights.len(), 2, "both scene lights are uploaded");
    let point = light_of_type(&lights, 1.0);
    assert_eq!(
        point.color_intensity[3],
        luminous_intensity(POINT_POWER, -1.0)
    );
    for light in &lights {
        assert_eq!(
            light.spot_angles[3], 0.0,
            "no shadow slots without shadows: {:?}",
            light.spot_angles
        );
    }
}

#[test]
fn shadowed_scene_lights_keep_their_intensity_and_get_shadow_slots() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    assert!(app.world.get_resource::<ShadowConfig>().is_some());

    let lights = uploaded_lights(&mut app, &gpu);

    assert_eq!(lights.len(), 2, "both scene lights are uploaded");
    let sun = light_of_type(&lights, 0.0);
    assert_eq!(sun.color_intensity[3], 3.0);
    assert_eq!(
        sun.spot_angles[2], 0.0,
        "the cascades start the shadow slots"
    );
    assert!(
        sun.spot_angles[3] >= 1.0,
        "the sun casts cascades: {:?}",
        sun.spot_angles
    );
    let point = light_of_type(&lights, 1.0);
    assert_eq!(
        point.color_intensity[3],
        luminous_intensity(POINT_POWER, -1.0)
    );
    assert_eq!(
        point.spot_angles[3], POINT_SHADOW_FACES,
        "the point light renders its six faces: {:?}",
        point.spot_angles
    );
}

#[test]
fn forward_plus_builds_its_clustering_pipeline_once() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    let forward_plus = ForwardPlusLightingFeature::new();
    app.world
        .resource_mut::<RenderPipeline>()
        .insert_feature(0, Box::new(forward_plus.clone()));

    for _ in 0..3 {
        app.run_frame(FrameExecution::UpdateAndRender);
    }

    assert_eq!(
        forward_plus.cluster_pipeline_builds(),
        1,
        "three frames share one clustering pipeline"
    );
}

#[test]
fn lights_can_disable_shadows_without_disabling_their_illumination() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, false);
    let spot = app.world.spawn();
    app.world.add_component(
        spot,
        SpotLight3D {
            casts_shadows: false,
            ..Default::default()
        },
    );
    app.world.add_component(spot, GlobalTransform3D::identity());

    let lights = uploaded_lights(&mut app, &gpu);
    assert_eq!(lights.len(), 3);
    for light in lights {
        assert!(light.color_intensity[3] > 0.0);
        assert_eq!(
            light.spot_angles[3], 0.0,
            "disabled shadows reserve no slots"
        );
    }
}
