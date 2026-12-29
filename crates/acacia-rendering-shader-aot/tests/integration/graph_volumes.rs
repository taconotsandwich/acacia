use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::{Phase, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePipeline, ComputePipelineDescriptor,
    FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline as GpuPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuTextureId, TexturePool, TextureStore};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetDescriptor,
    FrameTargetKind, PipelineSlot, RenderCorePlugin, RenderOutputDescriptor, RenderResources, RenderTargetSettings,
    ResourceSizing, drive_render_pipeline,
};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ColorTargetState};
use acacia_rhi::{
    ColorWrites, Extent3d, MultisampleState, PrimitiveState, ShaderStages, StorageTextureAccess, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use acacia_shader_test_support::shader_backend;

const SIZE: u32 = 64;
const VOLUME: ShaderVariantSet = ShaderVariantSet {
    name: "graph_volumes_fill",
    root_path: "tests/graph_volumes_fill.wgsl",
    root_source: "
@group(0) @binding(0) var volume: texture_storage_3d<rgba8unorm, write>;
@compute @workgroup_size(4, 4, 1)
fn cs_main(@builtin(global_invocation_id) position: vec3<u32>) {
    textureStore(volume, vec3<i32>(position), vec4<f32>(f32(position.z + 1u) / 4.0, 0.0, 0.0, 1.0));
}
",
    includes: &[],
    define_sets: &[&[]],
};
const SHOW: ShaderVariantSet = ShaderVariantSet {
    name: "graph_volumes_show",
    root_path: "tests/graph_volumes_show.wgsl",
    root_source: "
@group(0) @binding(0) var volume: texture_3d<f32>;
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let slice = min(u32(position.x) / 16u, 3u);
    return textureLoad(volume, vec3<i32>(4, 4, i32(slice)), 0);
}
",
    includes: &[],
    define_sets: &[&[]],
};
const TEST_SHADERS: &[ShaderVariantSet] = &[VOLUME, SHOW];

#[derive(Clone)]
struct VolumePipelines {
    fill: Arc<ComputePipeline>,
    show: Arc<GpuPipeline>,
    storage_layout: Arc<BindGroupLayout>,
    sampled_layout: Arc<BindGroupLayout>,
    array: GpuTextureId,
}
impl Resource for VolumePipelines {}

struct VolumeFeature;
impl AcaciaRenderFeature for VolumeFeature {
    fn id(&self) -> &'static str {
        "test::graph_volumes"
    }
    fn name(&self) -> &str {
        "Graph volumes"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let pipelines = world.resource::<VolumePipelines>().clone();
            let fill = pipelines.clone();
            graph.add_compute_pass("fill_volume", |builder| {
                let volume_id = builder.write_volume(
                    "volume",
                    TextureFormat::Rgba8Unorm,
                    ResourceSizing::Fixed { width: 8, height: 8 },
                    4,
                );
                builder.set_compute_execute(move |context, resources| {
                    let handle = volume_handle(resources, volume_id);
                    assert_ne!(handle, fill.array, "a volume cannot reuse a pooled array");
                    let texture = resources.textures.texture(handle).unwrap();
                    assert_eq!(texture.dimension(), TextureDimension::D3, "volume dimensionality");
                    assert_eq!(texture.size(), extent());
                    assert_eq!(texture.sample_count(), 1, "compute volumes stay single sampled");
                    let group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("graph_volumes_fill"),
                            layout: &fill.storage_layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(resources.textures.view(handle).unwrap()),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&fill.fill);
                    pass.set_bind_group(0, &group, &[]);
                    pass.dispatch_workgroups(2, 2, 4);
                });
            });
            graph.add_pass("show_volume", |builder| {
                let volume_id = builder.read("volume");
                builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute(move |context, resources| {
                    let group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("graph_volumes_show"),
                            layout: &pipelines.sampled_layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(
                                    resources.textures.view(volume_handle(resources, volume_id)).unwrap(),
                                ),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&pipelines.show);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for VolumeFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

fn volume_handle(resources: &RenderResources, id: acacia_render::VirtualResourceId) -> GpuTextureId {
    resources.allocations.texture_handle(id).unwrap()
}
fn extent() -> Extent3d {
    Extent3d {
        width: 8,
        height: 8,
        depth_or_array_layers: 4,
    }
}
fn render(world: &mut World) {
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(world, RenderOutputDescriptor::default());
        },
    );
}

fn app(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, samples: u32, scale: f32) -> App {
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders.clone()));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);
    app.add_resource(RenderTargetSettings {
        sample_count: samples,
        render_scale: scale,
        ..Default::default()
    });
    let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
    let mut pool = app.world.remove_resource::<TexturePool>().unwrap();
    let array = pool.acquire(
        &mut textures,
        gpu,
        &TextureDescriptor::new(
            extent(),
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label("graph_volumes_array"),
    );
    pool.release(array);
    app.world.insert_resource(textures);
    app.world.insert_resource(pool);
    app.add_resource(pipelines(gpu, shaders, array));
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(VolumeFeature));
    app.add_resource(pipeline);
    acacia_render::config::RenderFeatureConstructorRegistry::ensure_in(&mut app.world);
    let empty = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new())).unwrap();
    acacia_render::config::apply_authored_config(&mut app.world, &empty).unwrap();
    let frame = FrameTargetDescriptor::new(
        FrameTargetKind::GameView,
        "graph_volumes_frame",
        SIZE,
        SIZE,
        TextureFormat::Rgba8Unorm,
    )
    .with_debug_readback()
    .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(frame);
    app.add_exclusive_system(Phase::Render, render);
    app
}

#[test]
fn graph_volumes_compute_and_sample_each_slice_without_reusing_arrays() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = Arc::new(
        build_shader_library(
            &[
                ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
                ("graph-volumes-test", TEST_SHADERS),
            ],
            &[shader_backend(&gpu)],
        )
        .unwrap(),
    );
    for samples in [1, 4] {
        for scale in [1.0, 0.5] {
            let mut app = app(&gpu, &shaders, samples, scale);
            for _ in 0..3 {
                app.run_frame(FrameExecution::RenderOnly);
                let frame = app.world.resource::<FrameTarget>();
                let textures = app.world.resource::<TextureStore>();
                let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
                    &gpu,
                    textures.texture(frame.texture).unwrap(),
                    SIZE,
                    SIZE,
                ));
                assert_eq!(pixels.len(), (SIZE * SIZE * 4) as usize);
                for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let stripe = (index as u32 % SIZE) / 16;
                    let expected = [64, 128, 191, 255][stripe as usize];
                    assert!(
                        pixel[0].abs_diff(expected) <= 1,
                        "slice {stripe}, samples {samples}, scale {scale}"
                    );
                    assert_eq!(&pixel[1..], &[0, 0, 255]);
                }
                let pool = app.world.resource::<TexturePool>();
                assert_eq!(pool.in_use_count(), 0);
                assert_eq!(pool.available_count(), 2, "reuse the volume on subsequent frames");
            }
        }
    }
}

fn pipelines(gpu: &GpuDevice, shaders: &ShaderLibrary, array: GpuTextureId) -> VolumePipelines {
    let storage_layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::WriteOnly,
                    format: TextureFormat::Rgba8Unorm,
                    view_dimension: TextureViewDimension::D3,
                },
                count: None,
            }])
            .with_label("graph_volumes_storage"),
        )
        .unwrap();
    let sampled_layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            }])
            .with_label("graph_volumes_sampled"),
        )
        .unwrap();
    let fill_shader = module(gpu, shaders, "graph_volumes_fill");
    let fill_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("graph_volumes_fill"),
            bind_group_layouts: &[Some(&storage_layout)],
            immediate_size: 0,
        })
        .unwrap();
    let fill = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("graph_volumes_fill"),
            layout: Some(&fill_layout),
            module: &fill_shader,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })
        .unwrap();
    let show_shader = module(gpu, shaders, "graph_volumes_show");
    let show_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("graph_volumes_show"),
            bind_group_layouts: &[Some(&sampled_layout)],
            immediate_size: 0,
        })
        .unwrap();
    let show = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("graph_volumes_show"),
            layout: Some(&show_layout),
            vertex: VertexState {
                module: &show_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &show_shader,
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
    VolumePipelines {
        fill: Arc::new(fill),
        show: Arc::new(show),
        storage_layout: Arc::new(storage_layout),
        sampled_layout: Arc::new(sampled_layout),
        array,
    }
}

fn module(gpu: &GpuDevice, shaders: &ShaderLibrary, name: &str) -> acacia_gpu::api::ShaderModule {
    gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package: shaders.package(&VariantKey::new(name, BTreeSet::new())).unwrap(),
    })
    .unwrap()
}
