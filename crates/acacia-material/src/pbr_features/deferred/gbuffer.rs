use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FilterMode,
    SamplerDescriptor,
};
use acacia_render::RenderResources;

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
    let depth = texture("depth_linear")?;
    let sampler = resources
        .gpu
        .create_sampler(&SamplerDescriptor {
            label: Some("gbuffer_sampler"),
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
                    binding: 9,
                    resource: BindingResource::TextureView(depth),
                },
            ],
        })
        .ok()
}
