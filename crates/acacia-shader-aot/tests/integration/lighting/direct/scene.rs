//! The scene the direct-light tests render: a PBR wall in the plane z = 0
//! filling the view of a camera 3 m in front of it, lit by what each test
//! spawns, and the probe that reads `hdr` back before tone mapping.

use std::collections::BTreeSet;
use std::f32::consts::PI;
use std::fmt;
use std::sync::{Arc, Mutex};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::{Entity, GlobalTransform3D, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBinding, BufferBindingType,
    BufferDescriptor, ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu::{
    BufferUsages, GpuDevice, ShaderStages, TextureSampleType, TextureStore, TextureViewDimension,
};
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::{CurrentRenderCameraOutput, ExposureMode};
use acacia_render::{
    FrameTargetDescriptor, PipelineSlot, RenderFeature, RenderGraph, RenderPipeline,
    RenderTargetSettings, RenderingPath, ScreenSize,
};
use acacia_render3d::{
    Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D, Projection,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::render2d_frame::{loaded, shader_backend};

/// The game view's width and height; `hdr` is this times the render scale.
pub(super) const SIZE: u32 = 64;
/// The probe's buffer: the size of `hdr`, then up to [`SIZE`] squared pixels.
const PIXEL_BYTES: u64 = (1 + SIZE as u64 * SIZE as u64) * 16;

/// One way to draw the scene.
#[derive(Clone, Copy, Debug)]
pub(super) struct Config {
    pub(super) path: RenderingPath,
    pub(super) samples: u32,
    pub(super) scale: f32,
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} at {}x, render scale {}",
            self.path, self.samples, self.scale
        )
    }
}

/// Forward and deferred, at 1 and 4 samples, at render scale 1 and 0.5.
pub(super) fn configs() -> impl Iterator<Item = Config> {
    [RenderingPath::Forward, RenderingPath::Deferred]
        .into_iter()
        .flat_map(|path| {
            [1, 4].into_iter().flat_map(move |samples| {
                [1.0, 0.5].into_iter().map(move |scale| Config {
                    path,
                    samples,
                    scale,
                })
            })
        })
}

/// Copies the resolved `hdr` into a buffer the test reads: its size first,
/// then its pixels row by row from the top.
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "lighting_direct_probe",
    root_path: "tests/lighting_direct_probe.wgsl",
    root_source: "
@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(hdr);
    if id.x == 0u && id.y == 0u {
        pixels[0] = vec4<f32>(f32(size.x), f32(size.y), 0.0, 0.0);
    }
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    pixels[1u + id.y * size.x + id.x] = textureLoad(hdr, vec2<i32>(id.xy), 0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[PROBE];

/// The renderer's shaders and the probe's.
pub(super) fn shader_library(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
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
        (
            "acacia-post/post3d",
            acacia_post::shader_registry::POST3D_VARIANT_SETS,
        ),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
        ("lighting-direct-test", TEST_SHADERS),
    ];
    Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap())
}

/// The probe's pipeline, the buffer it fills and the pre-exposure of the
/// frame it read.
#[derive(Clone)]
struct Probe {
    pipeline: Arc<ComputePipeline>,
    layout: Arc<BindGroupLayout>,
    pixels: Arc<Buffer>,
    pre_exposure: Arc<Mutex<f32>>,
}

impl Resource for Probe {}

fn probe(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Probe {
    let layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("lighting_direct_probe"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })
        .unwrap();
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("lighting_direct_probe"),
            package: shaders
                .package(&VariantKey::new("lighting_direct_probe", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let pipeline = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("lighting_direct_probe"),
            layout: Some(
                &gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                    label: Some("lighting_direct_probe"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                })
                .unwrap(),
            ),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })
        .unwrap();
    let pixels = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("lighting_direct_pixels"),
            size: PIXEL_BYTES,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();
    Probe {
        pipeline: Arc::new(pipeline),
        layout: Arc::new(layout),
        pixels: Arc::new(pixels),
        pre_exposure: Arc::new(Mutex::new(0.0)),
    }
}

/// Reads back the resolved `hdr` before it is tone mapped.
struct ProbeFeature;

impl RenderFeature for ProbeFeature {
    fn id(&self) -> &'static str {
        "test::lighting_direct_probe"
    }

    fn name(&self) -> &str {
        "Direct lighting probe"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let probe = world.resource::<Probe>().clone();
        let pre_exposure = world
            .get_resource::<CurrentRenderCameraOutput>()
            .expect("a camera output")
            .pre_exposure;
        *probe.pre_exposure.lock().unwrap() = pre_exposure;
        graph.add_compute_pass("lighting_direct_probe", |builder| {
            // What the tone map reads.
            let input = builder.read_scene_color();
            // The pixels leave the graph for the CPU.
            builder.keep();
            builder.set_compute_execute(move |context, resources| {
                let handle = resources
                    .allocations
                    .texture_handle(resources.resource_names[input.as_str()])
                    .unwrap();
                let hdr = resources.textures.view(handle).unwrap();
                let bind_group = resources
                    .gpu
                    .create_bind_group(&BindGroupDescriptor {
                        label: Some("lighting_direct_probe"),
                        layout: &probe.layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(hdr),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::Buffer(BufferBinding {
                                    buffer: &probe.pixels,
                                    offset: 0,
                                    size: None,
                                }),
                            },
                        ],
                    })
                    .unwrap();
                let pass = context.pass();
                pass.set_pipeline(&probe.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(SIZE / 8, SIZE / 8, 1);
            });
        });
    }
}

/// The camera, 3 m in front of the wall looking down -Z, its view spanning
/// the wall from -1.5 m to 1.5 m both ways, at a fixed EV100 of 0.
fn camera() -> (Camera3D, GlobalTransform3D) {
    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y: 2.0 * 0.5f32.atan(),
            aspect: 1.0,
            near: 0.1,
            far: 50.0,
        },
        exposure: ExposureSettings {
            mode: Some(ExposureMode::Fixed),
            ev100: 0.0,
            compensation: 0.0,
            ..ExposureSettings::default()
        },
        ..Default::default()
    };
    let transform = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, 3.0),
        rotation: Quat::from_rotation_y(PI),
        scale: Vec3::ONE,
    };
    (camera, transform)
}

/// Where the camera sees the wall through the centre of pixel (`x`, `y`) of
/// a `width` x `height` `hdr`, counted from the top left.
pub(super) fn wall_point(x: u32, y: u32, width: u32, height: u32) -> Vec3 {
    let (camera, transform) = camera();
    let inverse: Mat4 = (camera.projection_matrix() * camera.view_matrix(&transform)).inverse();
    let ndc_x = (x as f32 + 0.5) / width as f32 * 2.0 - 1.0;
    let ndc_y = 1.0 - (y as f32 + 0.5) / height as f32 * 2.0;
    let near = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.3));
    let far = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.6));
    near + (far - near) * (-near.z / (far.z - near.z))
}

/// Where the camera looks from.
pub(super) fn eye() -> Vec3 {
    camera().1.position
}

/// One frame's resolved `hdr`, before tone mapping.
pub(super) struct Frame {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pre_exposure: f32,
    pixels: Vec<Vec4>,
}

impl Frame {
    pub(super) fn pixel(&self, x: u32, y: u32) -> Vec3 {
        self.pixels[(y * self.width + x) as usize].truncate()
    }
}

/// A wall in front of a camera, drawn with one [`Config`].
pub(super) struct LitScene {
    gpu: GpuDevice,
    app: App,
    probe: Probe,
    wall: Entity,
}

impl LitScene {
    pub(super) fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, config: Config) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(shaders.clone()));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        // After the render core inserts the default settings, before the
        // plugins that build their pipelines at the sample count they name.
        app.add_resource(RenderTargetSettings {
            sample_count: config.samples,
            render_scale: config.scale,
            ..Default::default()
        });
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
        app.world.register_component::<MeshFilter3D>("MeshFilter3D");
        app.world
            .register_component::<MeshRenderer3D>("MeshRenderer3D");
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target);
        let probe = probe(gpu, shaders);
        app.add_resource(probe.clone());
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.shape_for(Some(config.path));
        // Area lights do not reach the light clusters, so the pipeline
        // shades every light at every pixel.
        assert!(pipeline.remove_feature("acacia::light_clusters"));
        let tonemap = pipeline.feature_index("acacia::tonemap").unwrap();
        pipeline.insert_feature(tonemap, Box::new(ProbeFeature));
        let gbuffer = pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::gbuffer" && feature.enabled);
        assert_eq!(gbuffer, config.path == RenderingPath::Deferred, "{config}");
        let (camera, transform) = camera();
        let entity = app.world.spawn();
        app.world.add_component(entity, camera);
        app.world.add_component(entity, transform);
        let wall = app.world.spawn();
        app.world.add_component(
            wall,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(wall, MeshRenderer3D::default());
        app.world.add_component(
            wall,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, -0.5),
                rotation: Quat::IDENTITY,
                scale: Vec3::new(40.0, 40.0, 1.0),
            },
        );
        Self {
            gpu: gpu.clone(),
            app,
            probe,
            wall,
        }
    }

    /// Draw the wall in `material` from the next frame on.
    pub(super) fn paint(&mut self, material: PbrMaterial) {
        let id = MaterialId(AssetId::new());
        self.app
            .world
            .resource_mut::<MaterialStore>()
            .insert(id, material);
        self.app
            .world
            .get_component_mut::<MeshRenderer3D>(self.wall)
            .unwrap()
            .material = id;
    }

    pub(super) fn spawn<L: Send + Sync + 'static>(
        &mut self,
        light: L,
        transform: GlobalTransform3D,
    ) -> Entity {
        let entity = self.app.world.spawn();
        self.app.world.add_component(entity, light);
        self.app.world.add_component(entity, transform);
        entity
    }

    pub(super) fn despawn(&mut self, entity: Entity) {
        assert!(self.app.world.despawn(entity));
    }

    pub(super) fn render(&mut self) -> Frame {
        self.app.run_frame(FrameExecution::UpdateAndRender);
        self.gpu.poll_wait().unwrap();
        let bytes = pollster::block_on(self.gpu.read_buffer(
            &self.probe.pixels,
            0..PIXEL_BYTES,
            None,
        ))
        .unwrap();
        let texels = bytes
            .as_chunks::<16>()
            .0
            .iter()
            .map(|texel| Vec4::from_array(bytemuck::cast::<[u8; 16], [f32; 4]>(*texel)))
            .collect::<Vec<_>>();
        Frame {
            width: texels[0].x as u32,
            height: texels[0].y as u32,
            pre_exposure: *self.probe.pre_exposure.lock().unwrap(),
            pixels: texels[1..].to_vec(),
        }
    }
}
