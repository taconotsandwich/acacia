//! The lights of a 3D scene reach the GPU light buffer the same way whatever
//! the frame's shadow setup is.

use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::api::{
    CommandEncoderDescriptor, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, TextureStore};
use acacia_light3d::{
    AtmosphereLight, DirectionalLight3D, PointLight3D, ShadowConfig, SpotLight3D, luminous_intensity,
};
use acacia_material::{AcaciaLightClustersFeature, CameraUniformBuffer, GpuLight3D, LightBuffer3D};
use acacia_render::{AcaciaRenderer, FrameTargetDescriptor, ScreenSize};
use acacia_render3d::Camera3D;
use acacia_rhi::{
    AttachmentOps, Color, ColorTargetState, Extent3d, LoadOp, StoreOp, TextureDescriptor, TextureDimension,
    TextureUsages,
};
use acacia_rhi::{ColorWrites, MultisampleState, PrimitiveState, TextureFormat};
use acacia_shader::{ShaderVariantCache, VariantKey};
use acacia_shader_aot::{
    LIGHTING_SHADER_IMPORT, ProjectShaderSource, build_player_shader_library, build_shader_library,
};
use glam::{Quat, Vec3};

use acacia_shader_test_support::shader_backend;

const SIZE: u32 = 64;

#[derive(Default)]
struct OutputShadows(Vec<(acacia_core::Entity, acacia_light3d::shadow::ShadowBuffer)>);
impl acacia_ecs::Resource for OutputShadows {}

fn record_output_shadows(world: &mut acacia_ecs::World) {
    use acacia_light3d::shadow::{ShadowBuffer, ShadowState, ShadowUniformBuffer};
    let camera = world.resource::<acacia_render::CurrentRenderCamera>().entity.unwrap();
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
            assert_eq!(uploaded.light_vp[index], cascade.view_proj.to_cols_array_2d());
            assert_eq!(uploaded.split_depths[index], cascade.split_depth);
        }
        uploaded
    };
    world.resource_mut::<OutputShadows>().0.push((camera, uploaded));
}

#[test]
fn shadow_cascades_are_fitted_and_uploaded_for_each_camera_output() {
    use acacia_light3d::shadow::{ShadowBuffer, ShadowUniformBuffer};
    use acacia_render3d::{CameraLens, ProjectionType};
    use acacia_rhi::BufferUsages;
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    let mut cameras = Vec::new();
    app.world
        .query_each::<(acacia_core::Entity, &Camera3D), acacia_ecs::Active, ()>(|(entity, _)| cameras.push(entity));
    let first = cameras[0];
    app.world.add_component(
        first,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
            .with_lens(CameraLens {
                field_of_view: 0.6,
                near_clip: 0.2,
                far_clip: 30.0,
                ..CameraLens::default()
            }),
    );
    app.world.add_component(
        first,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-40.0, 2.0, 10.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    let second = app.world.spawn();
    app.world.add_component(
        second,
        Camera3D::default()
            .with_projection_type(ProjectionType::Orthographic {
                left: -8.0,
                right: 8.0,
                bottom: -5.0,
                top: 5.0,
            })
            .with_lens(CameraLens {
                near_clip: 0.5,
                far_clip: 70.0,
                ..CameraLens::default()
            })
            .with_priority(10),
    );
    app.world.add_component(
        second,
        acacia_ecs::engine::world_transform_3d(Vec3::new(70.0, 10.0, 20.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    app.world.resource_mut::<ShadowConfig>().max_distance = 100.0;

    // Readback instrumentation keeps the production uniform layout and adds a copy source.
    let buffer = app.world.resource_mut::<BufferStore>().create(
        &gpu,
        &acacia_rhi::BufferDescriptor::labeled(
            "per_output_shadow_readback",
            std::mem::size_of::<ShadowBuffer>() as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        ),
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
    for ((entity, uploaded), (expected, far)) in outputs.0.iter().zip([(first, 30.0), (second, 70.0)]) {
        assert_eq!(*entity, expected);
        let last = uploaded.cascade_count as usize - 1;
        assert!(
            (uploaded.split_depths[last] - far).abs() < 1e-4,
            "each output uses its own far clip: got {}, expected {far}",
            uploaded.split_depths[last]
        );
        let camera = app.world.get_component::<Camera3D>(*entity).unwrap();
        let transform = app.world.get_component::<WorldTransform3D>(*entity).unwrap();
        let inverse = (camera.view_matrix(&transform) * camera.projection_matrix())
            .to_glam()
            .inverse();
        let light = glam::Mat4::from_cols_array_2d(&uploaded.light_vp[last]);
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                let corner = inverse.project_point3(Vec3::new(x, y, 1.0));
                let clip = light.project_point3(corner);
                assert!(
                    clip.x.abs() <= 1.01 && clip.y.abs() <= 1.01 && (-0.01..=1.01).contains(&clip.z),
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

/// Emitter radius of the scene's point light, in metres.
const POINT_RADIUS: f32 = 0.6;

/// A project shader reading the uploaded lights through the public lighting
/// ABI. It writes the point light's source radius to green, its shadow flags
/// to blue in fifths and the directional light's atmosphere role to alpha
/// in fifths.
const LIGHTING_ABI_PROBE: &str = "
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    var probe = vec4<f32>(0.0);
    for (var i = 0u; i < acacia_light_buffer.count; i = i + 1u) {
        let light = acacia_light_buffer.lights[i];
        if (light.direction_type.w == 0.0) {
            probe.a = f32(light.params.z) * 0.2;
        } else if (light.direction_type.w == 1.0) {
            probe.g = light.shape.w;
            probe.b = f32(light.params.x) * 0.2;
        }
    }
    return probe;
}
";

/// A 3D app drawing into a 64x64 game view, with one camera, one directional
/// light, the primary atmosphere light, and one point light.
fn lit_app(gpu: &GpuDevice, casts_shadows: bool) -> App {
    let registries = [
        ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
        ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
        ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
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
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let target =
        FrameTargetDescriptor::game_view(SIZE, SIZE).create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target);

    let camera = app.world.spawn();
    app.world.add_component(camera, Camera3D::default());
    app.world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 2.0, 10.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_atmosphere_light(AtmosphereLight::Primary)
            .with_color(acacia_core::Color::WHITE)
            .unwrap()
            .with_intensity(3.0)
            .unwrap()
            .with_casts_shadows(casts_shadows),
    );
    app.world.add_component(
        sun,
        acacia_ecs::engine::world_transform_3d(
            glam::Vec3::ZERO,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            glam::Vec3::ONE,
        ),
    );

    let lamp = app.world.spawn();
    app.world.add_component(
        lamp,
        PointLight3D::default()
            .with_color(acacia_core::Color::WHITE)
            .unwrap()
            .with_intensity(POINT_POWER)
            .unwrap()
            .with_range(10.0)
            .unwrap()
            .with_casts_shadows(casts_shadows)
            .with_source_radius(POINT_RADIUS)
            .unwrap(),
    );
    app.world.add_component(
        lamp,
        acacia_ecs::engine::world_transform_3d(Vec3::new(1.0, 3.0, 0.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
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
    assert_eq!(point.color_intensity[3], luminous_intensity(POINT_POWER, -1.0));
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
    assert_eq!(sun.spot_angles[2], 0.0, "the cascades start the shadow slots");
    assert!(
        sun.spot_angles[3] >= 1.0,
        "the sun casts cascades: {:?}",
        sun.spot_angles
    );
    let point = light_of_type(&lights, 1.0);
    assert_eq!(point.color_intensity[3], luminous_intensity(POINT_POWER, -1.0));
    assert_eq!(
        point.spot_angles[3], POINT_SHADOW_FACES,
        "the point light renders its six faces: {:?}",
        point.spot_angles
    );
}

#[test]
fn light_clusters_build_their_pipeline_once() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    let clusters = AcaciaLightClustersFeature::new();
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    assert!(
        pipeline.remove_feature("acacia::light_clusters"),
        "the plugins add the light clusters"
    );
    pipeline.add_feature(Box::new(clusters.clone()));

    for _ in 0..3 {
        app.run_frame(FrameExecution::UpdateAndRender);
    }

    assert_eq!(
        clusters.cluster_pipeline_builds(),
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
    app.world
        .add_component(spot, SpotLight3D::default().with_casts_shadows(false));
    app.world.add_component(spot, WorldTransform3D::identity());

    let lights = uploaded_lights(&mut app, &gpu);
    assert_eq!(lights.len(), 3);
    for light in lights {
        assert!(light.color_intensity[3] > 0.0);
        assert_eq!(light.spot_angles[3], 0.0, "disabled shadows reserve no slots");
    }
}

/// Draw [`LIGHTING_ABI_PROBE`], built the way a project build bakes a project
/// shader, over the lights the app's last frame uploaded, and return the
/// colour it writes.
fn lighting_abi_probe(app: &App, gpu: &GpuDevice) -> [u8; 4] {
    let source = ProjectShaderSource {
        surface: None,
        library_key: "project://lighting_abi_probe".to_string(),
        virtual_path: "assets/shaders/lighting_abi_probe.wgsl".to_string(),
        source: format!("#import \"{LIGHTING_SHADER_IMPORT}\"\n{LIGHTING_ABI_PROBE}"),
    };
    let (library, _) = build_player_shader_library(
        &[],
        std::slice::from_ref(&source),
        &[],
        &[shader_backend(gpu)],
        None,
        &|| false,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("lighting_abi_probe"),
            package: library
                .package(&VariantKey::new(source.library_key.as_str(), BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let groups = app.world.resource::<BindGroupStore>();
    let camera = app.world.resource::<CameraUniformBuffer>();
    let lights = app.world.resource::<LightBuffer3D>();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("lighting_abi_probe"),
            bind_group_layouts: &[
                Some(groups.get_layout(camera.layout).unwrap()),
                Some(groups.get_layout(lights.bind_group_layout).unwrap()),
            ],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("lighting_abi_probe"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
        .unwrap();
    let texture = gpu
        .create_texture(
            &TextureDescriptor::new(
                Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("lighting_abi_probe"),
        )
        .unwrap();
    let view = texture.create_view(&Default::default());
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("lighting_abi_probe"),
    });
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: AttachmentOps {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, groups.get_group(camera.bind_group).unwrap(), &[]);
        pass.set_bind_group(1, groups.get_group(lights.bind_group).unwrap(), &[]);
        pass.draw(0..3, 0..1);
    }
    gpu.submit(encoder.finish()).unwrap();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, &texture, SIZE, SIZE));
    pixels[..4].try_into().unwrap()
}

#[test]
fn project_shaders_read_the_uploaded_lights_through_the_lighting_abi() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = lit_app(&gpu, true);
    app.run_frame(FrameExecution::UpdateAndRender);

    // The point light's 0.6 m radius, its casts-shadows flag in fifths,
    // and the sun's primary atmosphere role in fifths.
    assert_eq!(&lighting_abi_probe(&app, &gpu)[1..], &[153, 51, 51]);
}

/// Draw a white PBR wall at `wall_z` seen from (0, 0, 10) under `projection`
/// with or without `acacia::light_clusters`, returning all RGBA8 pixels and
/// the uploaded light count.
fn render_lit_wall_image(
    gpu: &GpuDevice,
    wall_z: f32,
    projection: acacia_render3d::ProjectionType,
    clustered: bool,
    add_lights: impl FnOnce(&mut App),
) -> (Vec<u8>, u32) {
    use acacia_core::AssetId;
    use acacia_material::{MaterialStore, PbrMaterial};
    use acacia_mesh::primitives::cube_mesh;
    use acacia_render3d::{CameraLens, MaterialId, MeshRenderer};

    let (mut app, target, camera) = crate::scene_fixture::composed_mixed_app(gpu, false, &[], false, 1);
    if !clustered {
        let mut renderer = app.world.resource_mut::<AcaciaRenderer>();
        assert!(renderer.remove_feature("acacia::light_clusters"));
    }
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        cam.set_projection_type(projection);
        let lens = cam.lens();
        cam.set_lens(CameraLens {
            field_of_view: 0.8,
            near_clip: 0.1,
            far_clip: 100.0,
            ..lens
        });
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure);
        cam.set_clear_color([0.0, 0.0, 0.0, 1.0]);
    }
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 10.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );

    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::WHITE)
            .with_roughness(1.0),
    );
    let wall = app.world.spawn();
    app.world.add_component(
        wall,
        acacia_render3d::engine::mesh_filter_from_handle(acacia_shader_test_support::loaded(cube_mesh())),
    );
    app.world
        .add_component(wall, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        wall,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 0.0, wall_z - 0.5),
            Quat::IDENTITY,
            Vec3::new(40.0, 40.0, 1.0),
        ),
    );

    add_lights(&mut app);
    let pixels = crate::scene_fixture::render(&mut app, &target, gpu);
    let light_count = app.world.resource::<LightBuffer3D>().count;
    (pixels, light_count)
}

fn render_lit_wall(gpu: &GpuDevice, add_lights: impl FnOnce(&mut App)) -> ([u8; 4], u32) {
    let (pixels, count) = render_lit_wall_image(
        gpu,
        0.0,
        acacia_render3d::ProjectionType::Perspective { aspect: 1.0 },
        true,
        add_lights,
    );
    (crate::scene_fixture::pixel(&pixels, SIZE / 2), count)
}

fn spawn_point_light(app: &mut App, color: acacia_core::Color, intensity: f32, range: f32, pos: Vec3) {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        PointLight3D::default()
            .with_color(color)
            .unwrap()
            .with_intensity(intensity)
            .unwrap()
            .with_range(range)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::ONE),
    );
}

fn spawn_spot_light(app: &mut App, intensity: f32, range: f32, inner: f32, outer: f32, pos: Vec3, rot: Quat) {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        SpotLight3D::default()
            .with_color(acacia_core::Color::WHITE)
            .unwrap()
            .with_intensity(intensity)
            .unwrap()
            .with_range(range)
            .unwrap()
            .with_inner_angle(0.0)
            .unwrap()
            .with_outer_angle(outer)
            .unwrap()
            .with_inner_angle(inner)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world
        .add_component(entity, acacia_ecs::engine::world_transform_3d(pos, rot, Vec3::ONE));
}

fn spawn_weak_distant_point_lights(app: &mut App, count: usize) {
    for i in 0..count {
        let pos = Vec3::new((i as f32 - 31.5) * 0.05, 0.0, 30.0);
        spawn_point_light(app, acacia_core::Color::WHITE, 1.0, 50.0, pos);
    }
}

#[test]
fn cluster_overflow_keeps_strong_nearby_lights_past_the_64_light_cluster_limit() {
    use acacia_light3d::RectLight;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let face_wall = Quat::from_rotation_y(std::f32::consts::PI);
    let spawn_bright_point = |app: &mut App| {
        spawn_point_light(app, acacia_core::Color::WHITE, 400.0, 10.0, Vec3::new(0.0, 0.0, 2.0));
    };
    let spawn_bright_spot = |app: &mut App| {
        spawn_spot_light(app, 400.0, 10.0, 0.35, 0.5, Vec3::new(0.0, 0.0, 2.0), face_wall);
    };
    let spawn_bright_rect = |app: &mut App| {
        let rect = app.world.spawn();
        app.world.add_component(
            rect,
            RectLight::default()
                .with_color(acacia_core::Color::WHITE)
                .unwrap()
                .with_intensity(400.0)
                .unwrap()
                .with_size(Vector2::splat(2.0))
                .unwrap()
                .with_casts_shadows(false),
        );
        app.world.add_component(
            rect,
            acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 2.0), face_wall, Vec3::ONE),
        );
    };

    let (reference_point, _) = render_lit_wall(&gpu, spawn_bright_point);
    assert!(
        reference_point[1] >= 120,
        "reference nearby point light must brighten the wall, got {reference_point:?}"
    );
    let (overflow_point, count) = render_lit_wall(&gpu, |app| {
        spawn_weak_distant_point_lights(app, 64);
        spawn_bright_point(app);
    });
    assert_eq!(count, 65);
    assert!(
        overflow_point[1] >= reference_point[1].saturating_sub(8),
        "65th nearby bright point light was dropped by 64 weak distant lights: got {overflow_point:?}, \
         reference {reference_point:?}"
    );

    let (reference_spot, _) = render_lit_wall(&gpu, spawn_bright_spot);
    assert!(
        reference_spot[1] >= 120,
        "reference nearby spot light must brighten the wall, got {reference_spot:?}"
    );
    let (overflow_spot, spot_count) = render_lit_wall(&gpu, |app| {
        spawn_bright_spot(app);
        spawn_weak_distant_point_lights(app, 64);
    });
    assert_eq!(spot_count, 65);
    assert!(
        overflow_spot[1] >= reference_spot[1].saturating_sub(8),
        "nearby bright spot light was dropped by 64 weak distant point lights: got {overflow_spot:?}, \
         reference {reference_spot:?}"
    );

    let (reference_rect, _) = render_lit_wall(&gpu, spawn_bright_rect);
    assert!(
        reference_rect[1] >= 120,
        "reference nearby rect light must brighten the wall, got {reference_rect:?}"
    );
    let (overflow_rect, rect_count) = render_lit_wall(&gpu, |app| {
        spawn_bright_rect(app);
        spawn_weak_distant_point_lights(app, 64);
    });
    assert_eq!(rect_count, 65);
    assert!(
        overflow_rect[1] >= reference_rect[1].saturating_sub(8),
        "nearby bright rect light was dropped by 64 weak distant point lights: got {overflow_rect:?}, \
         reference {reference_rect:?}"
    );
}

#[test]
fn cluster_overflow_never_evicts_directional_lights_under_stronger_local_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let spawn_dim_red_sun = |app: &mut App| {
        let sun = app.world.spawn();
        app.world.add_component(
            sun,
            DirectionalLight3D::default()
                .with_color(acacia_core::Color::RED)
                .unwrap()
                .with_intensity(2.0)
                .unwrap()
                .with_casts_shadows(false),
        );
        app.world.add_component(
            sun,
            acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::from_rotation_y(std::f32::consts::PI), Vec3::ONE),
        );
    };

    let (sun_only, _) = render_lit_wall(&gpu, spawn_dim_red_sun);
    assert!(
        sun_only[0] >= 60 && sun_only[2] <= 2,
        "dim red directional light must tint the wall red, got {sun_only:?}"
    );

    let (combined, count) = render_lit_wall(&gpu, |app| {
        spawn_dim_red_sun(app);
        for i in 0..70 {
            spawn_point_light(
                app,
                acacia_core::Color::BLUE,
                200.0 + i as f32,
                15.0,
                Vec3::new(0.0, 0.0, 2.0),
            );
        }
    });
    assert_eq!(count, 71);
    assert!(
        combined[2] >= 180,
        "bright blue local lights must illuminate the wall, got {combined:?}"
    );
    assert!(
        combined[0] >= sun_only[0].saturating_sub(4),
        "directional light was evicted by 70 stronger local lights: got {combined:?}, sun_only {sun_only:?}"
    );
}

#[test]
fn cluster_overflow_is_independent_of_light_spawn_order() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // 80 overlapping lights with strictly distinct strengths: 3 distinct
    // coloured lights at z = 2 plus 77 distinct weaker lights at z = 12.
    let mut specs: Vec<(acacia_core::Color, f32, f32, f32)> = (0..77)
        .map(|k| (acacia_core::Color::WHITE, 0.5 + 0.08 * k as f32, 30.0, 12.0))
        .collect();
    specs.push((acacia_core::Color::RED, 120.0, 20.0, 2.0));
    specs.push((acacia_core::Color::GREEN, 80.0, 20.0, 2.0));
    specs.push((acacia_core::Color::BLUE, 50.0, 20.0, 2.0));

    let render_order = |order: &[usize]| -> [u8; 4] {
        let (px, count) = render_lit_wall(&gpu, |app| {
            for &idx in order {
                let (color, intensity, range, z) = specs[idx];
                spawn_point_light(app, color, intensity, range, Vec3::new(0.0, 0.0, z));
            }
        });
        assert_eq!(count, 80);
        px
    };

    let forward: Vec<usize> = (0..specs.len()).collect();
    let reversed: Vec<usize> = (0..specs.len()).rev().collect();
    let mut interleaved = Vec::with_capacity(specs.len());
    for i in 0..specs.len() / 2 {
        interleaved.push(i);
        interleaved.push(specs.len() - 1 - i);
    }

    let px_forward = render_order(&forward);
    let px_reversed = render_order(&reversed);
    let px_interleaved = render_order(&interleaved);

    for c in 0..3 {
        assert!(
            (40..=245).contains(&px_forward[c]),
            "channel {c} must stay unsaturated so overflow differences are visible, got {px_forward:?}"
        );
    }
    for (label, got) in [("reversed", px_reversed), ("interleaved", px_interleaved)] {
        assert!(
            got.iter().zip(px_forward).all(|(a, b)| a.abs_diff(b) <= 1),
            "spawn order {label} differed from forward: got {got:?}, forward {px_forward:?}"
        );
    }
}

#[test]
fn cluster_narrow_spot_lights_every_reached_cluster_and_culls_backward_spots() {
    use acacia_render3d::ProjectionType;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let face_wall = Quat::from_rotation_y(std::f32::consts::PI);
    let sideways = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let projections = [
        ("perspective", ProjectionType::Perspective { aspect: 1.0 }),
        (
            "orthographic",
            ProjectionType::Orthographic {
                left: -4.0,
                right: 4.0,
                bottom: -4.0,
                top: 4.0,
            },
        ),
    ];
    let cases = [
        // Narrow spot shining on a near wall (depth 4) and a far wall (depth 35).
        (
            "near_narrow_spot",
            6.0,
            Vec3::new(0.0, 0.0, 9.0),
            face_wall,
            0.04,
            0.08,
            60.0,
            10.0,
        ),
        (
            "far_narrow_spot",
            -25.0,
            Vec3::new(0.0, 0.0, 5.0),
            face_wall,
            0.04,
            0.08,
            200.0,
            40.0,
        ),
        // Spot seated inside the cluster bounding sphere covering the wall at z = 0.
        (
            "inside_cluster_sphere",
            0.0,
            Vec3::new(0.0, 0.0, 1.5),
            face_wall,
            0.2,
            0.35,
            100.0,
            10.0,
        ),
        // Obtuse spot (`cos_outer < 0`) pointing sideways so the wall lies past 90 degrees.
        (
            "obtuse_spot",
            0.0,
            Vec3::new(0.0, 0.0, 2.0),
            sideways,
            1.6,
            2.0,
            400.0,
            15.0,
        ),
    ];

    for (proj_name, projection) in projections {
        for (case_name, wall_z, pos, rot, inner, outer, intensity, range) in cases {
            let spawn_spot = |app: &mut App| spawn_spot_light(app, intensity, range, inner, outer, pos, rot);
            let (clustered, _) = render_lit_wall_image(&gpu, wall_z, projection, true, spawn_spot);
            let (unclustered, _) = render_lit_wall_image(&gpu, wall_z, projection, false, spawn_spot);
            let peak = unclustered.as_chunks::<4>().0.iter().map(|p| p[1]).max().unwrap_or(0);
            assert!(
                peak >= 80,
                "{proj_name}/{case_name}: unclustered reference must light the wall, peak green {peak}"
            );
            let max_diff = clustered
                .iter()
                .zip(&unclustered)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            assert!(
                max_diff <= 2,
                "{proj_name}/{case_name}: clustered spot diverged from unclustered (max_diff={max_diff})"
            );
        }
    }

    // 64 bright acute spots outside the cluster bounding sphere pointing away
    // from the wall (+Z) must be cone-culled rather than evicting a dimmer
    // nearby point light shining on the wall.
    let spawn_nearby_point = |app: &mut App| {
        spawn_point_light(app, acacia_core::Color::WHITE, 200.0, 10.0, Vec3::new(0.0, 0.0, 2.0));
    };
    let (reference, _) = render_lit_wall(&gpu, spawn_nearby_point);
    let (with_backward_spots, count) = render_lit_wall(&gpu, |app| {
        for _ in 0..64 {
            spawn_spot_light(app, 5000.0, 50.0, 0.2, 0.4, Vec3::new(0.0, 0.0, 4.0), Quat::IDENTITY);
        }
        spawn_nearby_point(app);
    });
    assert_eq!(count, 65);
    assert!(
        with_backward_spots[1] >= reference[1].saturating_sub(4),
        "backward acute spots were not cone-culled and displaced the point light: \
         got {with_backward_spots:?}, reference {reference:?}"
    );
}

#[test]
fn cluster_with_exactly_64_lights_keeps_every_light_unchanged() {
    use acacia_render3d::ProjectionType;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let spawn_64 = |app: &mut App| {
        spawn_weak_distant_point_lights(app, 63);
        spawn_point_light(app, acacia_core::Color::RED, 150.0, 15.0, Vec3::new(0.0, 0.0, 2.0));
    };
    let proj = ProjectionType::Perspective { aspect: 1.0 };
    let (clustered, count) = render_lit_wall_image(&gpu, 0.0, proj, true, spawn_64);
    let (unclustered, _) = render_lit_wall_image(&gpu, 0.0, proj, false, spawn_64);
    assert_eq!(count, 64);
    let center = crate::scene_fixture::pixel(&clustered, SIZE / 2);
    assert!(center[0] >= 120, "64th light must illuminate the wall, got {center:?}");
    let max_diff = clustered
        .iter()
        .zip(&unclustered)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(
        max_diff <= 1,
        "exactly 64 overlapping lights differed from unclustered (max_diff={max_diff})"
    );
}
