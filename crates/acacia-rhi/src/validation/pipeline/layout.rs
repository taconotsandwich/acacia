use crate::{
    BindGroupLayoutDescriptor, BindingType, BufferBindingType, GraphicsCapabilities, RhiResult,
};

use super::super::common::limit;
use super::shader::validate_stage_binding_limits;

pub fn validate_pipeline_layouts(
    _object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if layouts.len() > capabilities.limits.max_bind_groups as usize {
        return Err(limit(
            "max_bind_groups",
            layouts.len() as u64,
            u64::from(capabilities.limits.max_bind_groups),
        ));
    }
    let mut dynamic_uniform = 0u32;
    let mut dynamic_storage = 0u32;
    for layout in layouts {
        for entry in &layout.entries {
            if let BindingType::Buffer {
                ty,
                has_dynamic_offset: true,
                ..
            } = entry.ty
            {
                match ty {
                    BufferBindingType::Uniform => dynamic_uniform += 1,
                    BufferBindingType::Storage { .. } => dynamic_storage += 1,
                }
            }
        }
    }
    if dynamic_uniform
        > capabilities
            .limits
            .max_dynamic_uniform_buffers_per_pipeline_layout
    {
        return Err(limit(
            "max_dynamic_uniform_buffers_per_pipeline_layout",
            u64::from(dynamic_uniform),
            u64::from(
                capabilities
                    .limits
                    .max_dynamic_uniform_buffers_per_pipeline_layout,
            ),
        ));
    }
    if dynamic_storage
        > capabilities
            .limits
            .max_dynamic_storage_buffers_per_pipeline_layout
    {
        return Err(limit(
            "max_dynamic_storage_buffers_per_pipeline_layout",
            u64::from(dynamic_storage),
            u64::from(
                capabilities
                    .limits
                    .max_dynamic_storage_buffers_per_pipeline_layout,
            ),
        ));
    }
    let non_sampler_bindings = layouts
        .iter()
        .flat_map(|layout| &layout.entries)
        .filter(|entry| !matches!(entry.ty, BindingType::Sampler(_)))
        .count();
    if non_sampler_bindings > capabilities.limits.max_non_sampler_bindings as usize {
        return Err(limit(
            "max_non_sampler_bindings",
            non_sampler_bindings as u64,
            u64::from(capabilities.limits.max_non_sampler_bindings),
        ));
    }
    validate_stage_binding_limits(layouts, capabilities)?;
    Ok(())
}
