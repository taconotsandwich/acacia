//! Volumetric fog reaches the lit scene: the froxel volume the scatter and
//! integrate passes fill dims and lights `hdr` by each pixel's depth, at one
//! sample and multisampled, with each light's glow where the camera sees it.

use acacia_core::engine::ToGlam;
use std::f32::consts::{FRAC_PI_6, PI};
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::{Phase, Resource, World, WorldTransform3D};
use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, BindingResource, Buffer, BufferInitDescriptor};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_material::{GpuLight3D, MAX_LIGHTS_3D};
use acacia_post::{AcaciaVolumetricFeature, VolumetricConfig};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT, FrameTargetDescriptor,
    FrameTargetKind, PipelineSlot, RenderCorePlugin, RenderOutputDescriptor, RenderTargetSettings,
    drive_render_pipeline, engine::RhiRenderGraph,
};
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use acacia_rhi::{BufferUsages, TextureFormat};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::build_shader_library;
use glam::{UVec3, Vec3, Vec4};

use acacia_shader_test_support::shader_backend;

mod builds;
mod lighting;
mod pipelines;
mod shadows;
use pipelines::{FogPipelines, TEST_SHADERS, fog_pipelines};

const SIZE: u32 = 64;
const NEAR: f32 = 0.5;
const FAR: f32 = 60.0;
const FOV_Y: f32 = FRAC_PI_6;
const PRE_EXPOSURE: f32 = 0.5;
const DENSITY: f32 = 0.1;
const SCATTERING: f32 = 0.5;
const ABSORPTION: f32 = 0.1;
/// The WGSL `LightBuffer3D`: a count padded to 16 bytes, then room for
/// [`MAX_LIGHTS_3D`] lights.
const LIGHT_BUFFER_BYTES: usize = 16 + MAX_LIGHTS_3D * std::mem::size_of::<GpuLight3D>();
const PIXEL_BYTES: u64 = (SIZE * SIZE * 16) as u64;

/// A white sun shining straight down, unshadowed.
const SUN_INTENSITY: f32 = 10.0;
const SUN: [[f32; 4]; 4] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.0, -1.0, 0.0, 0.0],
    [1.0, 1.0, 1.0, SUN_INTENSITY],
    [0.0, 0.0, -1.0, 0.0],
];

/// The point light's height above the view axis, at [`LAMP_DISTANCE`] in
/// front of the camera.
const LAMP_HEIGHT: f32 = 1.5;
const LAMP_DISTANCE: f32 = 10.0;
/// A white, unshadowed point light reaching 8 m.
const LAMP: [[f32; 4]; 4] = [
    [0.0, LAMP_HEIGHT, LAMP_DISTANCE, 8.0],
    [0.0, 0.0, 0.0, 1.0],
    [1.0, 1.0, 1.0, 100.0],
    [0.0, 0.0, -1.0, 0.0],
];

/// What the camera looks at: an unlit colour at a depth on each half of the
/// view, in fog lit by one light.
#[derive(Clone, Copy)]
struct FogScene {
    color: Vec3,
    left_depth: f32,
    right_depth: f32,
    light: [[f32; 4]; 4],
}

impl Resource for FogScene {}

/// Draws the [`FogScene`] colour, pre-exposed as the renderer pre-exposes
/// light, into `hdr` with its depths, so at more than one sample `hdr` and
/// `depth` are multisampled.
struct SceneFeature;

impl AcaciaRenderFeature for SceneFeature {
    fn id(&self) -> &'static str {
        "test::volumetric_fog_scene"
    }

    fn name(&self) -> &str {
        "Volumetric fog scene"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            shadows::build(graph, world);
            let pipelines = world.resource::<FogPipelines>().clone();
            let scene = *world.resource::<FogScene>();
            let settings = *world.resource::<RenderTargetSettings>();
            let pre_exposure = world
                .get_resource::<CurrentRenderCameraOutput>()
                .map_or(1.0, |output| output.pre_exposure);
            let color = scene.color * pre_exposure;
            let split = (graph.viewport_width() / 2) as f32;
            let uniform: Vec<u8> = [
                color.x,
                color.y,
                color.z,
                1.0,
                ndc_depth(scene.left_depth),
                ndc_depth(scene.right_depth),
                split,
                0.0,
            ]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
            graph.add_pass("fog_scene", |builder| {
                builder.write_color("hdr", settings.hdr_format);
                builder.write_depth("depth", settings.depth_format);
                builder.set_execute(move |context, resources| {
                    let buffer = resources
                        .gpu
                        .create_buffer_init(&BufferInitDescriptor {
                            label: Some("volumetric_fog_scene"),
                            contents: &uniform,
                            usage: BufferUsages::UNIFORM,
                        })
                        .unwrap();
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("volumetric_fog_scene"),
                            layout: &pipelines.scene_layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: buffer.as_entire_binding(),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&pipelines.scene);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for SceneFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }
}

/// Reads back the resolved `hdr` after every feature before it drew there.
struct ProbeFeature;

impl AcaciaRenderFeature for ProbeFeature {
    fn id(&self) -> &'static str {
        "test::volumetric_fog_probe"
    }

    fn name(&self) -> &str {
        "Volumetric fog probe"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let pipelines = world.resource::<FogPipelines>().clone();
            graph.add_compute_pass("fog_probe", |builder| {
                let hdr_id = builder.read("hdr");
                // The pixels leave the graph for the CPU.
                builder.keep();
                builder.set_compute_execute(move |context, resources| {
                    let hdr = resources
                        .allocations
                        .texture_handle(hdr_id)
                        .and_then(|handle| resources.textures.view(handle).ok())
                        .expect("the resolved hdr");
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("volumetric_fog_probe"),
                            layout: &pipelines.probe_layout,
                            entries: &[
                                BindGroupEntry {
                                    binding: 0,
                                    resource: BindingResource::TextureView(hdr),
                                },
                                BindGroupEntry {
                                    binding: 1,
                                    resource: pipelines.pixels.as_entire_binding(),
                                },
                            ],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&pipelines.probe);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(SIZE / 8, SIZE / 8, 1);
                });
            });
            // The frame target needs a writer; what the view shows there is not
            // what this test reads.
            graph.add_pass("present", |builder| {
                builder.read("hdr");
                builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute(|_, _| {});
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ProbeFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

/// The camera output the frame renders.
#[derive(Clone)]
struct FogView(RenderOutputDescriptor);

impl Resource for FogView {}

fn render_fog_view(world: &mut World) {
    let view = world.resource::<FogView>().0.clone();
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(world, view);
        },
    );
}

/// The camera at the origin, looking down +Z with +Y up.
fn camera() -> Camera3D {
    Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(1.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(FOV_Y)
                .with_near_clip(NEAR)
                .with_far_clip(FAR),
        )
        .unwrap()
}

/// The depth-buffer value of a point `view_depth` metres in front of the
/// camera.
fn ndc_depth(view_depth: f32) -> f32 {
    let clip = camera().projection_matrix().to_glam() * Vec4::new(0.0, 0.0, -view_depth, 1.0);
    clip.z / clip.w
}

fn fog() -> VolumetricConfig {
    VolumetricConfig {
        grid_size: UVec3::new(32, 32, 32),
        enabled: true,
    }
}

fn light_buffer(light: [[f32; 4]; 4], role: u32) -> Vec<u8> {
    let mut bytes = vec![0; LIGHT_BUFFER_BYTES];
    bytes[..4].copy_from_slice(&1u32.to_le_bytes());
    let record = GpuLight3D {
        position_range: light[0],
        direction_type: light[1],
        color_intensity: light[2],
        spot_angles: light[3],
        shape: [0.0; 4],
        params: [0, 0, role, 0],
        extra: GpuLight3D::DEFAULT_EXTRA,
    };
    let end = 16 + std::mem::size_of::<GpuLight3D>();
    bytes[16..end].copy_from_slice(bytemuck::bytes_of(&record));
    bytes
}

/// An app that renders `scene` at `sample_count` samples per pixel, and the
/// buffer its probe copies the resolved `hdr` pixels into.
fn fog_app(
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    sample_count: u32,
    scene: FogScene,
    config: VolumetricConfig,
) -> (App, Arc<Buffer>) {
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders.clone()));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);
    app.world.register_component::<Camera3D>("Camera3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let settings = RenderTargetSettings {
        sample_count,
        ..RenderTargetSettings::default()
    };
    app.add_resource(settings);
    let pipelines = fog_pipelines(gpu, shaders, settings);
    let pixels = Arc::clone(&pipelines.pixels);
    app.add_resource(pipelines);
    app.add_resource(scene);
    app.add_resource(acacia_post::AtmosphereApplyPipelines::default());
    let mut buffers = app.world.remove_resource::<acacia_gpu::BufferStore>().unwrap();
    let mut groups = app.world.remove_resource::<acacia_gpu::BindGroupStore>().unwrap();
    let mut camera_buffer = acacia_material::CameraUniformBuffer::new(gpu, &mut buffers, &mut groups);
    let view = camera().view_matrix(&WorldTransform3D::identity()).to_glam();
    let proj = camera().projection_matrix().to_glam();
    let view_proj = proj * view;
    let uniforms = acacia_material::CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: [0.0; 3],
        near: NEAR,
        far: FAR,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: PRE_EXPOSURE,
        unjittered_view_proj: view_proj.to_cols_array_2d(),
        prev_view_proj: view_proj.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    };
    camera_buffer.write_uniforms(gpu, &buffers, &uniforms).unwrap();
    app.add_resource(acacia_render3d::SceneCameraBuffer(camera_buffer.buffer));
    app.add_resource(camera_buffer);
    app.add_resource(buffers);
    app.add_resource(groups);
    let light_handle = app.world.resource_mut::<acacia_gpu::BufferStore>().create(
        gpu,
        &acacia_rhi::BufferDescriptor::labeled(
            "fog_scene_lights",
            LIGHT_BUFFER_BYTES as u64,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        ),
    );
    app.add_resource(acacia_light3d::SceneLightBuffer(light_handle));
    app.add_resource(acacia_render3d::VolumetricMedium {
        density: DENSITY,
        scattering: SCATTERING,
        absorption: ABSORPTION,
        anisotropy: 0.0,
    });
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SceneFeature));
    pipeline.add_feature(Box::new(AcaciaVolumetricFeature::with_config(config)));
    pipeline.add_feature(Box::new(ProbeFeature));
    app.add_resource(pipeline);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    let target = FrameTargetDescriptor::new(
        FrameTargetKind::GameView,
        "volumetric_fog_frame_target",
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    )
    .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.world.insert_resource(target);
    let entity = app.world.spawn();
    app.world.add_component(entity, camera());
    app.world.add_component(entity, WorldTransform3D::identity());
    app.add_resource(FogView(
        RenderOutputDescriptor::new(Some(entity), None)
            .with_kind(Some(CameraSourceKind::Camera3D))
            .with_pre_exposure(PRE_EXPOSURE),
    ));
    app.add_exclusive_system(Phase::Render, render_fog_view);
    (app, pixels)
}

/// Runs one frame of `app` and returns the resolved `hdr` pixels its probe
/// read, row by row from the top.
fn run_frame(gpu: &GpuDevice, app: &mut App, pixels: &Buffer) -> Vec<[f32; 4]> {
    let role = app
        .world
        .get_resource::<lighting::FogLightRole>()
        .map_or(0, |role| role.0);
    let lights = light_buffer(app.world.resource::<FogScene>().light, role);
    let handle = app.world.resource::<acacia_light3d::SceneLightBuffer>().0;
    gpu.write_buffer(
        app.world.resource::<acacia_gpu::BufferStore>().get(handle).unwrap(),
        0,
        &lights,
    )
    .unwrap();
    app.run_frame(FrameExecution::RenderOnly);
    gpu.poll_wait().unwrap();
    let bytes = pollster::block_on(gpu.read_buffer(pixels, 0..PIXEL_BYTES, None)).unwrap();
    bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|texel| {
            std::array::from_fn(|channel| {
                let start = channel * 4;
                f32::from_le_bytes(texel[start..start + 4].try_into().unwrap())
            })
        })
        .collect()
}

/// Renders one frame of `scene` at `sample_count` samples per pixel and
/// returns the resolved `hdr` pixels, row by row from the top.
fn render(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, sample_count: u32, scene: FogScene) -> Vec<[f32; 4]> {
    let (mut app, pixels) = fog_app(gpu, shaders, sample_count, scene, fog());
    run_frame(gpu, &mut app, &pixels)
}

/// What a pixel shows of a surface of `color` at `view_depth` through
/// homogeneous fog lit evenly by the sun: the surface dimmed by the fog in
/// front of it plus the light the fog scatters toward the camera, all
/// pre-exposed.
fn sunlit_fog(color: f32, view_depth: f32, x: u32, y: u32) -> f32 {
    let half_height = (FOV_Y / 2.0).tan();
    let ndc_x = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
    let ndc_y = 1.0 - (y as f32 + 0.5) / SIZE as f32 * 2.0;
    let ray = Vec3::new(ndc_x * half_height, ndc_y * half_height, 1.0);
    let distance = view_depth * ray.length();
    let extinction = (ABSORPTION + SCATTERING) * DENSITY;
    let inscatter = SUN_INTENSITY / (4.0 * PI) * SCATTERING * DENSITY;
    let transmittance = (-extinction * distance).exp();
    PRE_EXPOSURE * (color * transmittance + inscatter / extinction * (1.0 - transmittance))
}

fn shader_library(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    let registries = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
        ("volumetric-fog-test", TEST_SHADERS),
    ];
    Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap())
}

/// A surface at 4 m on the left half of the view and at 30 m on the right,
/// in fog the sun lights evenly.
const SUNLIT_SCENE: FogScene = FogScene {
    color: Vec3::new(1.0, 0.25, 0.0),
    left_depth: 4.0,
    right_depth: 30.0,
    light: SUN,
};

/// Asserts that every pixel shows its half of [`SUNLIT_SCENE`] through the
/// fog, naming the frame by `frame`.
fn assert_sunlit(pixels: &[[f32; 4]], frame: &str) {
    let scene = SUNLIT_SCENE;
    for (index, pixel) in pixels.iter().enumerate() {
        let (x, y) = (index as u32 % SIZE, index as u32 / SIZE);
        let depth = if x < SIZE / 2 {
            scene.left_depth
        } else {
            scene.right_depth
        };
        for (channel, &shown) in pixel.iter().enumerate().take(3) {
            let expected = sunlit_fog(scene.color[channel], depth, x, y);
            assert!(
                (shown - expected).abs() <= 0.03 * expected + 0.005,
                "{frame}, channel {channel} of pixel ({x}, {y}) at {depth} m shows \
                 {shown}, not {expected}"
            );
        }
    }
}

#[test]
fn fog_dims_and_lights_each_pixel_by_the_depth_it_sees() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    for sample_count in [1, 4] {
        let pixels = render(&gpu, &shaders, sample_count, SUNLIT_SCENE);
        assert_sunlit(&pixels, &format!("at {sample_count}x"));
    }
}

#[test]
fn a_point_light_glows_in_the_fog_where_the_camera_sees_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let scene = FogScene {
        color: Vec3::ZERO,
        left_depth: 30.0,
        right_depth: 30.0,
        light: LAMP,
    };
    // The row of the view the light projects to, counted from the top.
    let ndc_y = LAMP_HEIGHT / (LAMP_DISTANCE * (FOV_Y / 2.0).tan());
    let lamp_row = ((1.0 - ndc_y) / 2.0 * SIZE as f32) as usize;
    let mirrored_row = SIZE as usize - 1 - lamp_row;
    for sample_count in [1, 4] {
        let pixels = render(&gpu, &shaders, sample_count, scene);
        let rows: Vec<f32> = pixels
            .chunks(SIZE as usize)
            .map(|row| row.iter().map(|pixel| pixel[2]).sum::<f32>() / SIZE as f32)
            .collect();
        let brightest = (0..rows.len()).max_by(|&a, &b| rows[a].total_cmp(&rows[b])).unwrap();
        assert!(
            rows[brightest] > 0.01,
            "at {sample_count}x the fog shows no glow: {rows:?}"
        );
        assert!(
            brightest.abs_diff(lamp_row) <= 4,
            "at {sample_count}x the glow peaks on row {brightest}, not near the light's \
             row {lamp_row}: {rows:?}"
        );
        assert!(
            rows[mirrored_row] < 0.5 * rows[brightest],
            "at {sample_count}x row {mirrored_row}, the light's row mirrored, glows as \
             brightly as the light's: {rows:?}"
        );
    }
}
