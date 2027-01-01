use super::*;
use acacia_core::CompareFunction;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, FragmentState, PipelineLayoutDescriptor,
    RenderPipelineDescriptor, ShaderArtifactPackage, ShaderModuleDescriptor, VertexState,
};
use acacia_render::{RenderPassContext, RenderResources, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ColorTargetState, ColorWrites, DepthStencilState,
    MultisampleState, ShaderStages, TextureFormat, TextureSampleType, TextureViewDimension,
};

pub(crate) const DECAL_SCRATCH: [(&str, TextureFormat); 6] = [
    ("decal_albedo", TextureFormat::Rgba8Unorm),
    ("decal_normal", TextureFormat::Rgba16Float),
    ("decal_mr", TextureFormat::Rg8Unorm),
    ("decal_metadata", TextureFormat::Rgba16Uint),
    ("decal_original_normal", TextureFormat::Rg16Uint),
    ("decal_normal_hit", TextureFormat::R8Uint),
];
const PACKED: [(&str, TextureFormat); 3] = [
    ("albedo", TextureFormat::Rgba16Uint),
    ("normal", TextureFormat::Rgba16Uint),
    ("metallic_roughness", TextureFormat::Rg16Uint),
];

pub(super) fn build(graph: &mut RhiRenderGraph, world: &World, decode: bool) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let multisampled = settings.sample_count > 1;
    let mut defines = BTreeSet::new();
    if decode {
        defines.insert("DECODE".to_owned());
    }
    if multisampled {
        defines.insert("MULTISAMPLED".to_owned());
    }
    let package = world
        .get_resource::<acacia_shader::ShaderVariantCache>()
        .and_then(|cache| crate::shader_package::variant(cache.library(), "decal_codec", defines).ok());
    graph.add_pass(if decode { "decal_decode" } else { "decal_encode" }, |b| {
        let inputs = if decode { &PACKED[..] } else { &DECAL_SCRATCH[..] };
        let input_ids: Vec<VirtualResourceId> = inputs
            .iter()
            .map(|&(name, _)| {
                if multisampled {
                    b.read_multisampled(name)
                } else {
                    b.read(name)
                }
            })
            .collect();
        let outputs = if decode { &DECAL_SCRATCH[..] } else { &PACKED[..] };
        for &(name, format) in outputs {
            b.write_color(name, format);
        }
        if decode {
            b.read_depth("depth");
        } else {
            b.set_packed_normal_source("normal", "decal_normal");
        }
        b.set_execute_with_world(move |ctx, _, resources| {
            let Some(package) = package.as_ref() else {
                tracing::warn!("decal codec package missing");
                return;
            };
            if let Err(error) = draw(ctx, resources, package, settings, decode, &input_ids) {
                tracing::warn!("decal codec failed: {error}");
            }
        });
    });
}

fn draw(
    ctx: &mut RenderPassContext<'_>,
    resources: &RenderResources<'_>,
    package: &ShaderArtifactPackage,
    settings: RenderTargetSettings,
    decode: bool,
    input_ids: &[VirtualResourceId],
) -> Result<(), acacia_gpu::GpuError> {
    let inputs = if decode { &PACKED[..] } else { &DECAL_SCRATCH[..] };
    let outputs = if decode { &DECAL_SCRATCH[..] } else { &PACKED[..] };
    let entries = inputs
        .iter()
        .enumerate()
        .map(|(index, _)| BindGroupLayoutEntry {
            binding: index as u32,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: if decode || index >= 3 {
                    TextureSampleType::Uint
                } else {
                    TextureSampleType::Float { filterable: false }
                },
                view_dimension: TextureViewDimension::D2,
                multisampled: settings.sample_count > 1,
            },
            count: None,
        })
        .collect::<Vec<_>>();
    let gpu = resources.gpu;
    let layout =
        gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("decal_codec"))?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("decal_codec"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    })?;
    let module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("decal_codec"),
        package,
    })?;
    let targets = outputs
        .iter()
        .map(|&(_, format)| {
            Some(ColorTargetState {
                format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })
        })
        .collect::<Vec<_>>();
    let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("decal_codec"),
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
            targets: &targets,
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: decode.then_some(DepthStencilState {
            format: settings.depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: MultisampleState {
            count: settings.sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })?;
    let mut views = Vec::new();
    for (&id, &(name, _)) in input_ids.iter().zip(inputs.iter()) {
        let handle = if settings.sample_count > 1 {
            resources.allocations.attachment_handle(id)
        } else {
            resources.allocations.texture_handle(id)
        }
        .ok_or_else(|| acacia_gpu::GpuError::Command(format!("missing decal allocation {name}")))?;
        views.push(resources.textures.view(handle)?);
    }
    let entries = views
        .iter()
        .enumerate()
        .map(|(index, view)| BindGroupEntry {
            binding: index as u32,
            resource: BindingResource::TextureView(view),
        })
        .collect::<Vec<_>>();
    let group = gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("decal_codec"),
        layout: &layout,
        entries: &entries,
    })?;
    let pass = ctx.pass();
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
    Ok(())
}
