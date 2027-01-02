//! A water surface reaches the frame: deep, it hides what lies under it,
//! writes the depth of its waves for the passes after it, draws in every
//! view, foams where its waves fold and, as a lake, covers only its
//! footprint. `scene` checks the scene under it, `under` the view from below.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Quaternion, Vector2, Vector3};
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::{Entity, World, WorldTransform3D};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{BindGroupStore, GpuDevice, TextureStore};
use acacia_light3d::DirectionalLight3D;
use acacia_material::{CameraUniformBuffer, MaterialStore, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{CameraClearMode, CameraViewport, FrameTarget, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ColorTargetState, ColorWrites, MultisampleState,
    PrimitiveState, ShaderStages, TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_groups::ShaderRegistry;
use acacia_shader_test_support::{loaded, portable_gpu, shader_backend, shared_library};
use acacia_water::{WaterKind, WaterSurface};
use glam::{Quat, Vec3};

mod scene;
mod under;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 54;
const PROBE_FEATURE: &str = "test::water_depth_probe";

/// Paints each pixel the water's depth reaches by the height it puts the
/// surface at: green on the rest height, blue on a wave, red anywhere else.
/// The tolerance grows with distance by the slope across one pixel, since a
/// multisampled pixel resolves to its nearest sample, and by the precision
/// of the depth.
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "water_depth_probe",
    root_path: "shaders/tests/water_depth_probe.wgsl",
    root_source: "
#import \"../public/render/camera.wgsl\"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(1) @binding(0) var scene_depth: texture_depth_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(scene_depth));
    let depth = textureLoad(scene_depth, vec2<i32>(position.xy), 0);
    if depth >= 1.0 {
        discard;
    }
    let ndc = vec2<f32>(position.x / size.x * 2.0 - 1.0, 1.0 - position.y / size.y * 2.0);
    let point = camera.inv_view_proj * vec4<f32>(ndc, depth, 1.0);
    let height = point.y / point.w;
    let distance = length(point.xyz / point.w - camera.camera_position);
    let pixel = 2.0 / (camera.proj[1][1] * size.y);
    let tolerance = 0.02 + distance * pixel + 1e-6 * distance * distance;
    var colour = vec3<f32>(0.8, 0.0, 0.0);
    if abs(height) <= tolerance {
        colour = vec3<f32>(0.0, 0.8, 0.0);
    } else if abs(height) <= 4.0 {
        colour = vec3<f32>(0.0, 0.0, 0.8);
    }
    // Display-referred, as the engine's unlit shader writes its color.
    return vec4<f32>(colour, 1.0);
}
",
    // The shared camera declaration, as the engine's unlit shader includes it.
    includes: acacia_material::shader_registry::UNLIT_FORWARD.includes,
    define_sets: &[&[]],
};

const PROBES: &[ShaderVariantSet] = &[PROBE];

pub fn qualify(gpu: &GpuDevice) {
    let shaders = library(gpu);
    for sample_count in [1, 4] {
        for render_scale in [1.0, 0.75] {
            let case = format!("{sample_count}x at render scale {render_scale}");
            let mut scene = Scene::new(gpu, &shaders, sample_count, render_scale);
            scene.hides_what_lies_under_it(&case);
            scene.writes_the_depth_of_its_waves(&case);
            scene.draws_in_every_view(&case);
            scene.foams_where_its_waves_fold(&case);
            scene.shows_its_shallows(&case);
            scene.absorbs_with_depth(&case);
            scene.refracts_what_lies_under_it(&case);
            scene.fades_at_its_shore(&case);
            scene.looks_from_under_water(&case);
            scene.draws_a_lake_over_its_footprint(&case);
        }
    }
}

#[test]
fn wgpu_device_draws_water() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    qualify(&gpu);
}

#[test]
fn native_device_draws_water() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    qualify(&gpu);
}

fn library(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_post_shader_aot::register(&mut registry);
    acacia_rendering3d_shader_aot::register(&mut registry);
    acacia_water_shader_aot::register(&mut registry);
    registry.registries.push(("water-depth-probe", PROBES));
    shared_library(&registry, shader_backend(gpu))
}

/// An ocean at height zero, a red box sunk deep under it and a camera 10 m
/// above it looking 20 degrees down along +Z, under a sun behind the camera.
struct Scene {
    gpu: GpuDevice,
    app: App,
    target: FrameTarget,
    camera: Entity,
    water: Entity,
    sunk: Entity,
    sample_count: u32,
}

impl Scene {
    fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, sample_count: u32, scale: f32) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        app.add_resource(RenderTargetSettings {
            sample_count,
            render_scale: scale,
            ..Default::default()
        });
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_plugin(acacia_water::WaterPlugin);
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
            .with_debug_readback()
            .create(gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());

        let camera = spawn_camera(&mut app.world, Vec3::new(0.0, 10.0, 0.0));
        let sun = app.world.spawn();
        app.world.add_component(sun, DirectionalLight3D::default());
        app.world.add_component(
            sun,
            acacia_ecs::Transform3D::identity()
                .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.0, -0.8, 0.6)).to_script())
                .to_world(),
        );
        let sunk = spawn_box(&mut app.world, Vec3::new(0.0, -40.0, 77.0), Vec3::splat(20.0));
        let water = app.world.spawn();
        app.world.add_component(water, WaterSurface::default());
        app.world.add_component(water, WorldTransform3D::default());
        let mut scene = Self {
            gpu: gpu.clone(),
            app,
            target,
            camera,
            water,
            sunk,
            sample_count,
        };
        scene.render();
        scene
    }

    fn set_wind(&mut self, wind_speed: f32) {
        self.app
            .world
            .get_component_mut::<WaterSurface>(self.water)
            .unwrap()
            .set_wind_speed(wind_speed)
            .unwrap();
    }

    fn render(&mut self) -> Vec<[u8; 4]> {
        self.app.run_frame(FrameExecution::UpdateAndRender);
        let textures = self.app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &self.gpu,
            textures.texture(self.target.texture).unwrap(),
            self.target.width,
            self.target.height,
        ));
        pixels.as_chunks::<4>().0.to_vec()
    }

    /// Calm and under a wind, 30 m of water hide the box, its rows below the
    /// horizon show lit water or foam and the sky above it keeps the clear.
    fn hides_what_lies_under_it(&mut self, case: &str) {
        for wind_speed in [0.0, 8.0] {
            self.set_wind(wind_speed);
            let pixels = self.render();
            let case = format!("{case}, wind {wind_speed} m/s");
            let red = pixels.iter().filter(|pixel| pixel[0] > pixel[2]).count();
            assert_eq!(red, 0, "{case}: the box shows through the water");
            for (y, row) in pixels.chunks(WIDTH as usize).enumerate() {
                for (x, pixel) in row.iter().enumerate() {
                    if y <= 6 {
                        assert!(
                            pixel[..3].iter().all(|channel| *channel <= 8),
                            "{case}: the sky at ({x}, {y}) is {pixel:?}, not the clear"
                        );
                    } else if y >= 32 {
                        assert!(
                            lit_water(*pixel),
                            "{case}: the water at ({x}, {y}) is {pixel:?}, not lit water"
                        );
                    }
                }
            }
        }
    }

    /// The depth the passes after the water read puts calm water at its rest
    /// height and waves off it, within what a wave can reach.
    fn writes_the_depth_of_its_waves(&mut self, case: &str) {
        let probe = DepthProbe::new(&self.gpu, &self.app.world, self.sample_count);
        {
            self.app
                .world
                .resource_mut::<acacia_render::AcaciaRenderer>()
                .add_feature(Box::new(probe));
        }
        for (wind_speed, waves) in [(0.0, false), (8.0, true)] {
            self.set_wind(wind_speed);
            let pixels = self.render();
            let case = format!("{case}, wind {wind_speed} m/s");
            let count = |matches: fn([u8; 4]) -> bool| pixels.iter().filter(|pixel| matches(**pixel)).count();
            let (rest, wave, off) = (count(greenish), count(bluish), count(reddish));
            assert_eq!(off, 0, "{case}: {off} pixels of depth off the water");
            assert!(
                rest > pixels.len() / 4,
                "{case}: only {rest} pixels of depth on the rest height"
            );
            if waves {
                assert!(wave > 0, "{case}: no depth on a wave");
            } else {
                assert_eq!(wave, 0, "{case}: {wave} pixels of calm water off its rest");
            }
        }
        self.app
            .world
            .resource_mut::<acacia_render::AcaciaRenderer>()
            .remove_feature(PROBE_FEATURE);
    }

    /// A second view 20 km away along X sees water too: each view draws the
    /// clipmap around its own camera.
    fn draws_in_every_view(&mut self, case: &str) {
        self.set_wind(8.0);
        self.app
            .world
            .get_component_mut::<Camera3D>(self.camera)
            .unwrap()
            .set_viewport(half(0.0))
            .expect("valid viewport");
        let far = spawn_camera(&mut self.app.world, Vec3::new(20_000.0, 10.0, 0.0));
        let mut camera = self.app.world.get_component_mut::<Camera3D>(far).unwrap();
        camera.set_priority(1);
        camera.set_viewport(half(0.5)).expect("valid viewport");
        let pixels = self.render();
        for (name, columns) in [("near", 2..WIDTH / 2 - 2), ("far", WIDTH / 2 + 2..WIDTH - 2)] {
            for y in 36..HEIGHT {
                for x in columns.clone() {
                    let pixel = pixels[(y * WIDTH + x) as usize];
                    assert!(
                        lit_water(pixel),
                        "{case}: the {name} view's water at ({x}, {y}) is {pixel:?}"
                    );
                }
            }
        }
        // Back to the one view the other checks look through.
        assert!(self.app.world.despawn(far));
        self.app
            .world
            .get_component_mut::<Camera3D>(self.camera)
            .unwrap()
            .set_viewport(CameraViewport::FULL)
            .expect("valid viewport");
    }

    /// Calm water carries no foam. In a near gale the water whitens where its
    /// waves fold and stays clear between them.
    fn foams_where_its_waves_fold(&mut self, case: &str) {
        for (wind_speed, foams) in [(0.0, false), (16.0, true)] {
            self.set_wind(wind_speed);
            let pixels = self.render();
            let case = format!("{case}, wind {wind_speed} m/s");
            let water = &pixels[(32 * WIDTH) as usize..];
            let foam = water.iter().filter(|pixel| whitish(**pixel)).count();
            let clear = water.iter().filter(|pixel| bluish(**pixel)).count();
            if foams {
                assert!(foam > 0, "{case}: no foam on the water");
                assert!(clear > 0, "{case}: foam all over the water");
            } else {
                assert_eq!(foam, 0, "{case}: {foam} pixels of foam on calm water");
            }
        }
    }

    /// A 60 x 30 m lake centred 22 m ahead covers the box and the rows that
    /// look into it, and leaves the clear past its far shore.
    fn draws_a_lake_over_its_footprint(&mut self, case: &str) {
        self.set_wind(8.0);
        let mut lake = self.app.world.get_component_mut::<WaterSurface>(self.water).unwrap();
        lake.set_kind(WaterKind::Lake);
        lake.set_footprint(Vector2::new(60.0, 30.0)).unwrap();
        let mut wt = self
            .app
            .world
            .get_component_mut::<WorldTransform3D>(self.water)
            .unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 0.0, 22.0),
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let pixels = self.render();
        let red = pixels.iter().filter(|pixel| pixel[0] > pixel[2]).count();
        assert_eq!(red, 0, "{case}: the box shows through the lake");
        for (y, row) in pixels.chunks(WIDTH as usize).enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                if (11..=20).contains(&y) {
                    assert!(
                        pixel[..3].iter().all(|channel| *channel <= 8),
                        "{case}: past the lake ({x}, {y}) is {pixel:?}, not the clear"
                    );
                } else if y >= 30 {
                    assert!(
                        lit_water(*pixel),
                        "{case}: the lake at ({x}, {y}) is {pixel:?}, not lit water"
                    );
                }
            }
        }
    }
}

fn spawn_camera(world: &mut World, position: Vec3) -> Entity {
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK)
            .with_exposure(
                acacia_render3d::ExposureSettings::default()
                    .with_mode(Some(acacia_render::camera::ExposureMode::Fixed))
                    .with_ev100(10.0)
                    .with_compensation(0.0),
            )
            .unwrap(),
    );
    world.add_component(
        camera,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quat::from_rotation_x(20f32.to_radians()).to_script())
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    camera
}

/// A red box of `scale` m at `position`, unlit.
fn spawn_box(world: &mut World, position: Vec3, scale: Vec3) -> Entity {
    let material = MaterialId(AssetId::new());
    world.resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial::default().with_base_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
    );
    let cube = world.spawn();
    world.add_component(
        cube,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    world.add_component(cube, MeshRenderer::default().with_material(material.into()));
    world.add_component(
        cube,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(scale.to_script())
            .to_world(),
    );
    cube
}

fn half(x: f32) -> CameraViewport {
    CameraViewport {
        x,
        y: 0.0,
        width: 0.5,
        height: 1.0,
    }
}

fn mostly(pixel: [u8; 4], channel: usize) -> bool {
    pixel[channel] >= 64
        && (0..3).all(|other| other == channel || u16::from(pixel[channel]) >= u16::from(pixel[other]) + 32)
}

fn bluish(pixel: [u8; 4]) -> bool {
    mostly(pixel, 2)
}

fn greenish(pixel: [u8; 4]) -> bool {
    mostly(pixel, 1)
}

fn reddish(pixel: [u8; 4]) -> bool {
    mostly(pixel, 0)
}

/// A bright pixel with its channels close together: foam.
fn whitish(pixel: [u8; 4]) -> bool {
    let channels = &pixel[..3];
    let (low, high) = (channels.iter().min().unwrap(), channels.iter().max().unwrap());
    *low >= 96 && high - low <= 40
}

fn lit_water(pixel: [u8; 4]) -> bool {
    bluish(pixel) || whitish(pixel)
}

/// The probe pass, drawn after the water over the whole view.
struct DepthProbe {
    pipeline: Arc<RenderPipeline>,
    layout: Arc<BindGroupLayout>,
}

impl DepthProbe {
    fn new(gpu: &GpuDevice, world: &World, sample_count: u32) -> Self {
        let shaders = world.resource::<ShaderVariantCache>();
        let shader = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("water_depth_probe"),
                package: shaders
                    .library()
                    .package(&VariantKey::new("water_depth_probe", BTreeSet::new()))
                    .unwrap(),
            })
            .unwrap();
        let groups = world.resource::<BindGroupStore>();
        let camera = groups
            .get_layout(world.resource::<CameraUniformBuffer>().layout)
            .unwrap();
        let layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Depth,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }])
                .with_label("water_depth_probe"),
            )
            .unwrap();
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("water_depth_probe"),
                bind_group_layouts: &[Some(camera), Some(&layout)],
                immediate_size: 0,
            })
            .unwrap();
        let settings = *world.resource::<RenderTargetSettings>();
        let pipeline = gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("water_depth_probe"),
                layout: Some(&pipeline_layout),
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
                        format: settings.hdr_format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: PipelineCompilationOptions::default(),
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
            .unwrap();
        Self {
            pipeline: Arc::new(pipeline),
            layout: Arc::new(layout),
        }
    }
}

impl AcaciaRenderFeature for DepthProbe {
    fn id(&self) -> &'static str {
        PROBE_FEATURE
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Transparents)
    }

    fn order(&self) -> i32 {
        250
    }

    fn name(&self) -> &str {
        "Water depth probe"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let hdr_format = world.resource::<RenderTargetSettings>().hdr_format;
            let (pipeline, layout) = (Arc::clone(&self.pipeline), Arc::clone(&self.layout));
            graph.add_pass("water_depth_probe", move |builder| {
                let depth_id = builder.read("depth");
                builder.write_color("hdr", hdr_format);
                builder.set_execute_with_world(move |context, world, resources| {
                    let camera = world.resource::<CameraUniformBuffer>();
                    let camera = resources.bind_groups.get_group(camera.bind_group).unwrap();
                    let depth = resources.allocations.texture_handle(depth_id).unwrap();
                    let depth = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("water_depth_probe"),
                            layout: &layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(resources.textures.view(depth).unwrap()),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, camera, &[]);
                    pass.set_bind_group(1, &depth, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for DepthProbe {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}
