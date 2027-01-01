//! A 3D output drawn with a feature that samples `motion` writes there how
//! far each object that moved went on screen since the previous frame.

use acacia_core::engine::ToGlam;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::{Entity, Resource, World, WorldTransform3D};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline as GpuPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor,
    TexelCopyTextureInfo, VertexState,
};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_light3d::DirectionalLight3D;
use acacia_material::{LitMaterial, Material, MaterialStore, PbrMaterial, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::motion::MOTION;
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, FrameTarget};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter, MeshRenderer};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferDataLayout, ColorTargetState, Origin3d,
    TextureAspect,
};
use acacia_rhi::{
    ColorWrites, Extent3d, MultisampleState, PrimitiveState, ShaderStages, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet, VariantKey};
use glam::{Quat, Vec2, Vec3};

use crate::scene_fixture::{composed_mixed_app, look_orthographically, render};
use acacia_shader_test_support::{SIZE, loaded};

const PROBED: &str = "motion_probe_output";

/// Copies each pixel's `motion`, in pixels of the view, into an rgba8 image:
/// the motion at 16 pixels to a full channel around the middle in red and
/// green, whether an object wrote it in blue, and an opaque alpha.
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "motion_vectors_probe",
    root_path: "shaders/tests/motion_vectors_probe.wgsl",
    root_source: "
#import \"../common/motion.wgsl\"

@group(0) @binding(0) var<uniform> view: AcaciaCameraUniforms;
@group(1) @binding(0) var motion: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let stored = textureLoad(motion, vec2<i32>(position.xy), 0).xy;
    let size = vec2<f32>(textureDimensions(motion));
    // Every fixture uses an orthographic camera: camera XY motion is depth-independent.
    let pixels = scene_motion(view, stored, position.xy / size, 0.5) * size;
    let drawn = select(0.0, 1.0, any(stored != vec2<f32>(0.0)));
    return vec4<f32>(0.5 + pixels / 16.0, drawn, 1.0);
}
",
    includes: acacia_material::shader_registry::OBJECT_MOTION.includes,
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[PROBE];

/// How far the moving cubes go between the first frame and the second, in
/// pixels: right and up.
const MOVE: Vec2 = Vec2::new(4.0, -2.0);

/// The rows the checks read: through the unlit cubes, then the PBR ones.
const ROWS: [u32; 2] = [16, 48];

/// The image the probe copies `motion` into, and its pipeline.
#[derive(Clone)]
struct MotionProbe {
    output: GpuTextureId,
    outputs: std::collections::HashMap<Entity, GpuTextureId>,
    pipeline: Arc<GpuPipeline>,
    layout: Arc<BindGroupLayout>,
}

impl Resource for MotionProbe {}

/// Samples `motion` whenever it draws, copying it into the probe's image.
struct MotionProbeFeature;

impl AcaciaRenderFeature for MotionProbeFeature {
    fn id(&self) -> &'static str {
        "test::motion_probe"
    }

    fn name(&self) -> &str {
        "Motion probe"
    }

    fn reads_motion(&self) -> bool {
        true
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !graph.has_resource(MOTION) {
                return;
            }
            let probe = world.resource::<MotionProbe>().clone();
            let output = world
                .get_resource::<acacia_render::CurrentRenderCamera>()
                .and_then(|camera| camera.entity)
                .and_then(|camera| probe.outputs.get(&camera).copied())
                .unwrap_or(probe.output);
            graph.import_texture(PROBED, output);
            graph.add_pass("motion_probe", |builder| {
                let motion_id = builder.read(MOTION);
                builder.write_to(PROBED);
                builder.set_side_effect();
                builder.set_execute_with_world(move |context, world, resources| {
                    let motion = resources.allocations.texture_handle(motion_id).unwrap();
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("motion_vectors_probe"),
                            layout: &probe.layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(resources.textures.view(motion).unwrap()),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&probe.pipeline);
                    let camera = world.resource::<acacia_material::CameraUniformBuffer>();
                    pass.set_bind_group(0, resources.bind_groups.get_group(camera.bind_group).unwrap(), &[]);
                    pass.set_bind_group(1, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for MotionProbeFeature {}

#[test]
fn the_objects_that_moved_write_how_far_they_moved_on_screen() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Each pixel whose centre the moved cubes cover.
    check_motion(&gpu, 1, 9..=24);
}

#[test]
fn a_multisampled_pixel_takes_the_motion_of_its_nearest_sample() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Column 8 too, whose sample at x 0.875 alone the moved cubes cover:
    // it is nearer than the clear in the other three, so the pixel shows the
    // cube, and moves with it in full rather than by a quarter.
    check_motion(&gpu, 4, 8..=24);
}

/// Draw two cubes that move between the first frame and the second, one
/// unlit and one in the deferred PBR path, beside two that keep still, at
/// `sample_count` samples per pixel. Check that only the pixels `moved` of
/// the moving cubes hold motion on the second frame, and none on the frames
/// before and after.
fn check_motion(gpu: &GpuDevice, sample_count: u32, moved: std::ops::RangeInclusive<u32>) {
    check_motion_of(gpu, sample_count, moved, |app| {
        (store_material(app, unlit_blue()), store_material(app, glowing_blue()))
    });
}

/// [`check_motion`], with the cubes drawn in the materials `materials` loads
/// into the app: the unlit path's, then the deferred PBR path's.
fn check_motion_of(
    gpu: &GpuDevice,
    sample_count: u32,
    moved: std::ops::RangeInclusive<u32>,
    materials: impl FnOnce(&mut App) -> (MaterialId, MaterialId),
) {
    let (mut app, target, camera3d) =
        composed_mixed_app(gpu, false, &[("motion-vectors-test", TEST_SHADERS)], true, sample_count);
    look_orthographically(&mut app, camera3d);
    let (unlit, pbr) = materials(&mut app);
    install_probe(&mut app, gpu);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    // 16 pixels square; the moving ones end up with their left edges at
    // x 8.75, just left of column 9's centre and right of column 8's.
    let unlit_min = Vec2::new(8.75, 8.25);
    let pbr_min = Vec2::new(8.75, 40.25);
    let moving = [
        (spawn_cube_in(&mut app, unlit, unlit_min - MOVE), unlit_min),
        (spawn_cube_in(&mut app, pbr, pbr_min - MOVE), pbr_min),
    ];
    spawn_cube_in(&mut app, unlit, Vec2::new(40.0, 8.0));
    spawn_cube_in(&mut app, pbr, Vec2::new(40.0, 40.0));

    // Drawn for the first time, nothing has moved.
    let (_, motion) = render_probed(&mut app, &target, gpu);
    check_rows(&motion, |_| None, "the first frame");

    for (cube, min) in moving {
        *app.world.get_component_mut::<WorldTransform3D>(cube).unwrap() = covering(min);
    }
    let (frame, motion) = render_probed(&mut app, &target, gpu);
    for row in ROWS {
        // The cubes that keep still are drawn, and write nothing.
        let start = ((row * SIZE + 48) * 4) as usize;
        let still = &frame[start..start + 4];
        assert!(
            still[2] > still[0],
            "at {sample_count}x, the still cube on row {row} is drawn: got {still:?}"
        );
    }
    check_rows(
        &motion,
        |column| moved.contains(&column).then_some(MOVE),
        &format!("the frame the cubes moved, at {sample_count}x"),
    );

    let (_, motion) = render_probed(&mut app, &target, gpu);
    check_rows(&motion, |_| None, "the frame after the cubes stopped");
}

/// Create the probe's image and pipeline, and add the probe to the pipeline.
fn install_probe(app: &mut App, gpu: &GpuDevice) {
    let output = app.world.resource_mut::<TextureStore>().create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        )
        .with_label("motion_vectors_probe"),
    );
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("motion_vectors_probe"),
            package: app
                .world
                .resource::<ShaderVariantCache>()
                .library()
                .package(&VariantKey::new("motion_vectors_probe", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }])
            .with_label("motion_vectors_probe"),
        )
        .unwrap();
    let camera = app.world.resource::<acacia_material::CameraUniformBuffer>();
    let bindings = app.world.resource::<acacia_gpu::BindGroupStore>();
    let camera_layout = bindings.get_layout(camera.layout).unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("motion_vectors_probe"),
            bind_group_layouts: &[Some(camera_layout), Some(&layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("motion_vectors_probe"),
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
    drop(bindings);
    drop(camera);
    app.add_resource(MotionProbe {
        output,
        outputs: Default::default(),
        pipeline: Arc::new(pipeline),
        layout: Arc::new(layout),
    });
    app.world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(MotionProbeFeature));
}

/// Render one frame and read back the game view and the probe's image. The
/// image is cleared to a transparent black first, which the probe never
/// writes, so a frame it did not run in fails the checks.
fn render_probed(app: &mut App, target: &FrameTarget, gpu: &GpuDevice) -> (Vec<u8>, Vec<u8>) {
    let output = app.world.resource::<MotionProbe>().output;
    {
        let textures = app.world.resource::<TextureStore>();
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: textures.texture(output).unwrap(),
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            &vec![0; (SIZE * SIZE * 4) as usize],
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    }
    let frame = render(app, target, gpu);
    let textures = app.world.resource::<TextureStore>();
    let motion = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    (frame, motion)
}

/// Check that each pixel of [`ROWS`] in the probe's image holds the motion
/// `want` gives its column, in pixels, or none.
fn check_rows(probed: &[u8], want: impl Fn(u32) -> Option<Vec2>, case: &str) {
    let mut wrong = Vec::new();
    for row in ROWS {
        for column in 0..SIZE {
            let start = ((row * SIZE + column) * 4) as usize;
            let texel = &probed[start..start + 4];
            assert_eq!(texel[3], 255, "{case}: the probe ran");
            let decode = |channel: u8| (f32::from(channel) / 255.0 - 0.5) * 16.0;
            let got = (texel[2] == 255).then(|| Vec2::new(decode(texel[0]), decode(texel[1])));
            let want = want(column);
            let matches = match (got, want) {
                (None, None) => true,
                (Some(got), Some(want)) => got.distance(want) <= 0.1,
                _ => false,
            };
            if !matches {
                wrong.push(format!("({column}, {row}): got {got:?}, want {want:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{case}: {}", wrong.join("; "));
}

/// Spawn a cube in `material`, 16 pixels square, its top left corner at
/// `min`.
pub(super) fn spawn_cube(app: &mut App, material: impl Material, min: Vec2) -> Entity {
    let material = store_material(app, material);
    spawn_cube_in(app, material, min)
}

/// Put `material` in the app's material store, and return its id.
pub(super) fn store_material(app: &mut App, material: impl Material) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(id, material);
    id
}

/// [`spawn_cube`], drawn in the loaded material `material`.
pub(super) fn spawn_cube_in(app: &mut App, material: MaterialId, min: Vec2) -> Entity {
    let cube = app.world.spawn();
    app.world.add_component(
        cube,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(cube, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(cube, covering(min));
    cube
}

/// Where a cube 16 pixels square with its top left corner at `min`, in
/// pixels from the game view's, lies in the world `look_orthographically`
/// sees: world x is pixel x - 32 and world y is 32 - pixel y, and the unit
/// cube is centred on its position.
pub(super) fn covering(min: Vec2) -> WorldTransform3D {
    let half = SIZE as f32 / 2.0;
    let centre = min + Vec2::splat(8.0);
    acacia_ecs::engine::world_transform_3d(
        Vec3::new(centre.x - half, half - centre.y, 10.0),
        Quat::IDENTITY,
        Vec3::new(16.0, 16.0, 1.0),
    )
}

pub(super) fn unlit_blue() -> UnlitMaterial {
    UnlitMaterial::default().with_base_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0))
}

/// A black PBR material, which the deferred path draws, glowing blue.
fn glowing_blue() -> PbrMaterial {
    let exposure = Camera3D::default().exposure();
    PbrMaterial::default()
        .with_base_color(acacia_core::Color::BLACK)
        .with_emissive_color([0.0, 0.0, 1.0])
        .with_emissive_strength(1.0 / exposure.exposure_multiplier_at(exposure.ev100))
}

fn lit_blue() -> LitMaterial {
    LitMaterial::default().with_base_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0))
}

fn spawn_front_directional_light(app: &mut App) {
    app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    let light = app.world.spawn();
    app.world.add_component(light, DirectionalLight3D::default());
    app.world.add_component(
        light,
        acacia_ecs::engine::world_transform_3d(
            glam::Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::PI),
            glam::Vec3::ONE,
        ),
    );
}

#[test]
fn moving_lit_and_unlit_meshes_write_object_motion() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) =
        composed_mixed_app(&gpu, false, &[("motion-vectors-test", TEST_SHADERS)], true, 1);
    look_orthographically(&mut app, camera3d);
    install_probe(&mut app, &gpu);
    spawn_front_directional_light(&mut app);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");

    let unlit_min = Vec2::new(8.75, 8.25);
    let lit_min = Vec2::new(8.75, 40.25);
    let moving = [
        (
            spawn_cube(&mut app, unlit_blue().with_double_sided(true), unlit_min - MOVE),
            unlit_min,
        ),
        (spawn_cube(&mut app, lit_blue(), lit_min - MOVE), lit_min),
    ];
    spawn_cube(&mut app, unlit_blue(), Vec2::new(40.0, 8.0));
    spawn_cube(&mut app, lit_blue(), Vec2::new(40.0, 40.0));

    let (_, motion) = render_probed(&mut app, &target, &gpu);
    check_rows(&motion, |_| None, "the first frame for lit and unlit");
    assert!(
        app.world
            .resource::<acacia_material::OpaqueBatches>()
            .has_bucket(acacia_material::OpaqueBucket::Lit)
    );

    for (cube, min) in moving {
        *app.world.get_component_mut::<WorldTransform3D>(cube).unwrap() = covering(min);
    }
    let (frame, motion) = render_probed(&mut app, &target, &gpu);
    for row in ROWS {
        let start = ((row * SIZE + 48) * 4) as usize;
        let still = &frame[start..start + 4];
        assert!(
            still[2] > still[0],
            "the still cube on row {row} is drawn: got {still:?}"
        );
    }
    check_rows(
        &motion,
        |column| (9..=24).contains(&column).then_some(MOVE),
        "the frame the lit and unlit cubes moved",
    );

    let (_, motion) = render_probed(&mut app, &target, &gpu);
    check_rows(&motion, |_| None, "the frame after lit and unlit stopped");
}

#[test]
fn rigid_motion_batches_work_without_indirect_first_instance() {
    let Some(gpu) = super::render3d_bindings::render3d::fixture::gpu_without_first_instance(false) else {
        return;
    };
    check_motion(&gpu, 1, 9..=24);
}

#[test]
fn gpu_driven_instances_keep_their_own_previous_transforms() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in [(1, 1.0_f32), (4, 1.0), (1, 0.5), (4, 0.5)] {
        let (mut app, target, camera) =
            composed_mixed_app(&gpu, false, &[("motion-vectors-test", TEST_SHADERS)], true, samples);
        look_orthographically(&mut app, camera);
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        let second = app.world.spawn();
        let mut second_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
        second_camera.set_priority(second_camera.priority() + 1);
        let base = *app.world.get_component::<WorldTransform3D>(camera).unwrap();
        let second_transform = acacia_ecs::engine::world_transform_3d(
            base.position().to_glam() + Vec3::new(64.0, 0.0, 0.0),
            base.rotation().to_glam(),
            base.scale().to_glam(),
        );
        app.world.add_component(second, second_camera);
        app.world.add_component(second, second_transform);
        install_probe(&mut app, &gpu);
        let second_probe = app.world.resource_mut::<TextureStore>().create(
            &gpu,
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
            .with_label("second motion view"),
        );
        app.world
            .resource_mut::<MotionProbe>()
            .outputs
            .insert(second, second_probe);
        app.world.register_component::<MeshFilter>("MeshFilter");
        app.world.register_component::<MeshRenderer>("MeshRenderer");
        let moving = spawn_cube(&mut app, unlit_blue(), Vec2::new(4.75, 10.25));
        spawn_cube(&mut app, unlit_blue(), Vec2::new(40.0, 40.0));
        let other_moving = spawn_cube(&mut app, unlit_blue(), Vec2::new(76.75, 10.25));
        spawn_cube(&mut app, unlit_blue(), Vec2::new(104.0, 40.0));
        render_probed(&mut app, &target, &gpu);
        assert!(
            app.world
                .resource::<acacia_material::OpaqueBatches>()
                .has_bucket(acacia_material::OpaqueBucket::Unlit),
            "opaque unlit draws must enter OpaqueBatches"
        );
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(moving).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(other_moving).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() - Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let (_, motion) = render_probed(&mut app, &target, &gpu);
        let table = app.world.resource::<acacia_render3d::InstanceTable>();
        let record = *table.record(table.slot_of(other_moving).unwrap());
        drop(table);
        assert_eq!(
            record.model_matrix[3][0] - record.previous_model_matrix[3][0],
            -4.0,
            "the instance table must retain the previous rendered transform"
        );
        assert!(
            !app.world.resource::<acacia_material::OpaqueBatches>().is_empty(),
            "the moving object must be batched in OpaqueBatches"
        );
        let coordinate = (16.0 * scale) as u32;
        let start = ((coordinate * SIZE + coordinate) * 4) as usize;
        let texel = &motion[start..start + 4];
        assert_eq!(texel[2], 255, "moving GPU instance must write motion: {texel:?}");
        assert!(
            texel[0].abs_diff(((0.5 + 4.0 * scale / 16.0) * 255.0) as u8) <= 2,
            "shared motion convention: {texel:?}"
        );
        let textures = app.world.resource::<TextureStore>();
        let second_motion = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(second_probe).unwrap(),
            SIZE,
            SIZE,
        ));
        drop(textures);
        let other = &second_motion[start..start + 4];
        assert_eq!(other[2], 255, "the other camera sees its moving instance: {other:?}");
        let expected = ((0.5 - 4.0 * scale / 16.0) * 255.0) as u8;
        assert!(
            other[0].abs_diff(expected) <= 2,
            "independent previous transform: {other:?}"
        );
        let (_, still) = render_probed(&mut app, &target, &gpu);
        assert_eq!(still[start + 2], 0, "stopped instance must reserve zero");
    }
}

#[path = "motion_vectors/skinned.rs"]
mod skinned;

#[path = "motion_vectors/sprites.rs"]
#[cfg(feature = "acacia-lighting2d")]
mod sprites;

#[path = "motion_vectors/table.rs"]
mod table;

#[path = "motion_vectors/teleport.rs"]
mod teleport;

#[path = "motion_vectors/water.rs"]
#[cfg(feature = "acacia-water")]
mod water;

#[path = "motion_vectors/shader_graph.rs"]
#[cfg(feature = "test-shader-graphs")]
mod shader_graph;

#[path = "motion_vectors/cut.rs"]
mod cut;
