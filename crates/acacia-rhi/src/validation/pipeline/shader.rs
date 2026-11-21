use crate::{
    BindGroupLayoutDescriptor, BindingType, BufferBindingType, GraphicsCapabilities, RhiResult,
    ShaderStages,
};

use super::super::common::limit;

#[derive(Default)]
struct StageBindingCounts {
    sampled_textures: [u64; 3],
    samplers: [u64; 3],
    storage_buffers: [u64; 3],
    storage_textures: [u64; 3],
    uniform_buffers: [u64; 3],
    sampled_image_array_elements: [u64; 3],
    storage_image_array_elements: [u64; 3],
    uniform_buffer_array_elements: [u64; 3],
    storage_buffer_array_elements: [u64; 3],
    sampler_array_elements: [u64; 3],
}

pub fn validate_stage_binding_limits(
    layouts: &[&BindGroupLayoutDescriptor],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let mut counts = StageBindingCounts::default();
    for entry in layouts.iter().flat_map(|layout| &layout.entries) {
        if let Some(count) = entry.count {
            let destination = match entry.ty {
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                } => &mut counts.uniform_buffer_array_elements,
                BindingType::Buffer { .. } => &mut counts.storage_buffer_array_elements,
                BindingType::Sampler(_) => &mut counts.sampler_array_elements,
                BindingType::Texture { .. } => &mut counts.sampled_image_array_elements,
                BindingType::StorageTexture { .. } => &mut counts.storage_image_array_elements,
            };
            add_stages(destination, entry.visibility, u64::from(count));
            continue;
        }
        let destination = match entry.ty {
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            } => &mut counts.uniform_buffers,
            BindingType::Buffer { .. } => &mut counts.storage_buffers,
            BindingType::Sampler(_) => &mut counts.samplers,
            BindingType::Texture { .. } => &mut counts.sampled_textures,
            BindingType::StorageTexture { .. } => &mut counts.storage_textures,
        };
        add_stages(destination, entry.visibility, 1);
    }
    let limits = &capabilities.limits;
    for (name, actual, supported) in [
        (
            "max_sampled_textures_per_shader_stage",
            stage_max(counts.sampled_textures),
            limits.max_sampled_textures_per_shader_stage,
        ),
        (
            "max_samplers_per_shader_stage",
            stage_max(counts.samplers),
            limits.max_samplers_per_shader_stage,
        ),
        (
            "max_storage_buffers_per_shader_stage",
            stage_max(counts.storage_buffers),
            limits.max_storage_buffers_per_shader_stage,
        ),
        (
            "max_storage_textures_per_shader_stage",
            stage_max(counts.storage_textures),
            limits.max_storage_textures_per_shader_stage,
        ),
        (
            "max_uniform_buffers_per_shader_stage",
            stage_max(counts.uniform_buffers),
            limits.max_uniform_buffers_per_shader_stage,
        ),
        (
            "max_binding_array_sampled_image_elements_per_shader_stage",
            stage_max(counts.sampled_image_array_elements),
            limits.max_binding_array_sampled_image_elements_per_shader_stage,
        ),
        (
            "max_binding_array_storage_image_elements_per_shader_stage",
            stage_max(counts.storage_image_array_elements),
            limits.max_binding_array_storage_image_elements_per_shader_stage,
        ),
        (
            "max_binding_array_uniform_buffer_elements_per_shader_stage",
            stage_max(counts.uniform_buffer_array_elements),
            limits.max_binding_array_uniform_buffer_elements_per_shader_stage,
        ),
        (
            "max_binding_array_storage_buffer_elements_per_shader_stage",
            stage_max(counts.storage_buffer_array_elements),
            limits.max_binding_array_storage_buffer_elements_per_shader_stage,
        ),
        (
            "max_binding_array_sampler_elements_per_shader_stage",
            stage_max(counts.sampler_array_elements),
            limits.max_binding_array_sampler_elements_per_shader_stage,
        ),
    ] {
        if actual > u64::from(supported) {
            return Err(limit(name, actual, u64::from(supported)));
        }
    }
    Ok(())
}

fn add_stages(destination: &mut [u64; 3], visibility: ShaderStages, count: u64) {
    for (index, stage) in [
        ShaderStages::VERTEX,
        ShaderStages::FRAGMENT,
        ShaderStages::COMPUTE,
    ]
    .into_iter()
    .enumerate()
    {
        if visibility.contains(stage) {
            destination[index] = destination[index].saturating_add(count);
        }
    }
}

fn stage_max(values: [u64; 3]) -> u64 {
    values.into_iter().max().unwrap_or(0)
}
