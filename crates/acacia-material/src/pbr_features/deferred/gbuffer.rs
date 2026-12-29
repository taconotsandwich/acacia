use acacia_core::FilterMode;
use acacia_gpu::api::{BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer};
use acacia_render::{RenderResources, VirtualResourceId};
use acacia_rhi::SamplerDescriptor;

#[derive(Clone, Copy)]
pub(super) struct GBufferIds {
    pub(super) albedo: VirtualResourceId,
    pub(super) normal: VirtualResourceId,
    pub(super) metallic_roughness: VirtualResourceId,
    pub(super) emissive: VirtualResourceId,
    pub(super) model: VirtualResourceId,
    pub(super) depth: VirtualResourceId,
}

pub(super) fn bind(
    resources: &RenderResources<'_>,
    layout: &BindGroupLayout,
    ids: GBufferIds,
    instances: &Buffer,
) -> Option<BindGroup> {
    let texture = |id: VirtualResourceId| {
        let handle = resources.allocations.texture_handle(id)?;
        resources.textures.view(handle).ok()
    };
    let albedo = texture(ids.albedo)?;
    let normal = texture(ids.normal)?;
    let metallic_roughness = texture(ids.metallic_roughness)?;
    let emissive = texture(ids.emissive)?;
    let model = texture(ids.model)?;
    let depth_handle = resources.allocations.texture_handle(ids.depth)?;
    let depth_texture = resources.textures.texture(depth_handle).ok()?;
    let depth = depth_texture.create_view(&acacia_rhi::TextureViewDescriptor {
        aspect: acacia_rhi::TextureAspect::DepthOnly,
        ..Default::default()
    });
    let sampler = resources
        .gpu
        .create_sampler(&SamplerDescriptor {
            label: Some("gbuffer_sampler".into()),
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            ..Default::default()
        })
        .ok()?;
    resources
        .gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("gbuffer_textures"),
            layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(albedo),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(normal),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(metallic_roughness),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(emissive),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::TextureView(&depth),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: BindingResource::TextureView(model),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: instances.as_entire_binding(),
                },
            ],
        })
        .ok()
}
