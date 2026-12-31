use acacia_ecs::World;
use acacia_gpu::api::{BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_light2d::LightCookies2D;
use acacia_render::RenderResources;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages, TextureSampleType,
    TextureViewDimension,
};

pub(crate) fn layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    let [cookie_texture, cookie_sampler] = LightCookies2D::layout_entries(2, 3);
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            cookie_texture,
            cookie_sampler,
        ])
        .with_label("acacia.render2d.world_lighting"),
    )
}

pub(crate) fn bind(
    world: &World,
    resources: &RenderResources<'_>,
    layout: &BindGroupLayout,
    shadow_id: acacia_render::VirtualResourceId,
) -> Option<BindGroup> {
    let lights = world.get_resource::<acacia_light2d::LightBuffer2D>()?;
    let buffer = lights.buffer()?;
    let shadow = resources.allocations.texture_handle(shadow_id)?;
    let shadow = resources.textures.view(shadow).ok()?;
    let cookies = world.get_resource::<LightCookies2D>()?;
    let (cookie_atlas, cookie_sampler) = cookies.binding(resources.gpu).ok()?;
    resources
        .gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("acacia.render2d.world_lighting"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(shadow),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(cookie_atlas),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(cookie_sampler),
                },
            ],
        })
        .ok()
}
