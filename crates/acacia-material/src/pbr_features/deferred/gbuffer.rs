use acacia_core::FilterMode;
use acacia_gpu::api::{BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource};
use acacia_render::RenderResources;
use acacia_rhi::SamplerDescriptor;

pub(super) fn bind(resources: &RenderResources<'_>, layout: &BindGroupLayout) -> Option<BindGroup> {
    let texture = |name: &str| {
        let id = resources.resource_names.get(name)?;
        let handle = resources.allocations.texture_handle(*id)?;
        resources.textures.view(handle).ok()
    };
    let albedo = texture("albedo")?;
    let normal = texture("normal")?;
    let metallic_roughness = texture("metallic_roughness")?;
    let emissive = texture("emissive")?;
    let model = texture("model")?;
    let depth_id = resources.resource_names.get("depth")?;
    let depth_handle = resources.allocations.texture_handle(*depth_id)?;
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
            ],
        })
        .ok()
}
