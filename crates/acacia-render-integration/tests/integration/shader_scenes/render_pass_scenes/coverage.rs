use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineLayoutDescriptor,
    RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_render::AcaciaRenderer as FeaturePipeline;
use acacia_render::RenderPassEvent;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ColorTargetState, ColorWrites, Extent3d,
    MultisampleState, PrimitiveState, ShaderStages, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use super::{COVERED, HEIGHT, WIDTH};

const ID: &str = "subsurface_timing_coverage";
const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: ID,
    root_path: "shaders/tests/subsurface_timing_coverage.wgsl",
    root_source: "
@group(0) @binding(0) var irradiance: texture_2d<f32>;
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i & 2u) * 2 - 1), 0.0, 1.0);
}
@fragment fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<u32> {
    let value = textureLoad(irradiance, vec2<i32>(p.xy), 0);
    return vec4<u32>(u32(value.a > 0.0), u32(any(value.rgb > vec3<f32>(0.0))), 0u, 1u);
}",
    includes: &[],
    define_sets: &[&[]],
}];

struct Coverage {
    layout: BindGroupLayout,
    pipeline: RenderPipeline,
    target: GpuTextureId,
}

pub(super) fn assert_thirty_percent(app: &mut App, gpu: &GpuDevice) {
    let shaders = build_shader_library(&[(ID, SHADERS)], &[acacia_shader_test_support::shader_backend(gpu)]).unwrap();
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
            .with_label(ID),
        )
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(ID),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })
        .unwrap();
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some(ID),
            package: shaders.package(&VariantKey::new(ID, BTreeSet::new())).unwrap(),
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(ID),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Uint,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
        .unwrap();
    let target = app.world.resource_mut::<TextureStore>().create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Uint,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label(ID),
    );
    app.world
        .resource_mut::<FeaturePipeline>()
        .add_feature(Box::new(Diagnostic(Arc::new(Coverage {
            layout,
            pipeline,
            target,
        }))));
    app.run_frame(FrameExecution::UpdateAndRender);
    gpu.poll_wait().unwrap();
    let textures = app.world.resource::<TextureStore>();
    let data = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target).unwrap(),
        WIDTH,
        HEIGHT,
    ));
    drop(textures);
    assert_eq!(data.len(), (WIDTH * HEIGHT * 4) as usize);
    let mut covered = 0;
    let mut lit = 0;
    for pixel in data.as_chunks::<4>().0 {
        assert!(
            pixel[0] <= 1 && pixel[1] <= 1 && pixel[2] == 0 && pixel[3] == 1,
            "coverage probe must execute across the full 1080p output"
        );
        covered += usize::from(pixel[0]);
        lit += usize::from(pixel[1]);
    }
    assert_eq!(covered, COVERED, "actual split-alpha coverage must be 30 percent");
    assert_eq!(lit, covered, "all participating pixels must receive irradiance");
    assert!(app.world.resource_mut::<FeaturePipeline>().remove_feature(ID));
    println!("SSS untimed coverage: {covered}/{} pixels, lit={lit}", WIDTH * HEIGHT);
}

struct Diagnostic(Arc<Coverage>);

impl AcaciaRenderFeature for Diagnostic {
    fn id(&self) -> &'static str {
        ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        -100
    }

    fn name(&self) -> &str {
        "Untimed subsurface coverage"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.import_texture(ID, self.0.target);
            let coverage = Arc::clone(&self.0);
            graph.add_pass(ID, |b| {
                let sss_id = b.read("sss_irradiance");
                b.write_to(ID);
                b.set_side_effect();
                b.set_execute_with_world(move |context, _, resources| {
                    let handle = resources.allocations.texture_handle(sss_id).unwrap();
                    let source = resources
                        .textures
                        .texture(handle)
                        .unwrap()
                        .create_view(&TextureViewDescriptor::default());
                    let group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some(ID),
                            layout: &coverage.layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(&source),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_viewport(0.0, 0.0, WIDTH as f32, HEIGHT as f32, 0.0, 1.0)
                        .expect("valid viewport");
                    pass.set_scissor_rect(0, 0, WIDTH, HEIGHT);
                    pass.set_pipeline(&coverage.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for Diagnostic {}
