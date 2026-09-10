use std::collections::BTreeSet;

use acacia_rhi::{
    BlendFactor, BlendOperation, BlendState, BufferBindingType, PrimitiveTopology,
    RenderPipelineDescriptor, RhiError, RhiResult, TextureAspect, TextureFormat,
    TextureSampleClass, VertexFormat,
};
use ash::vk;

use super::{
    shader_interfaces::{ShaderLocationIo, ShaderNumericType},
    shader_reflection::{NativeShaderEntry, ShaderBindingType},
};

pub(super) fn validate_render_shader_interfaces(
    descriptor: &RenderPipelineDescriptor,
    vertex: &NativeShaderEntry,
    fragment: Option<&NativeShaderEntry>,
    limits: &vk::PhysicalDeviceLimits,
    vendor_id: u32,
    independent_blend: bool,
    depth_bias_clamp: bool,
) -> RhiResult<()> {
    validate_vertex_inputs(descriptor, vertex, limits)?;
    validate_interface_component_limit(
        &vertex.interface.outputs,
        vertex.interface.output_built_in_components,
        limits.max_vertex_output_components,
        "maxVertexOutputComponents",
    )?;
    if descriptor.primitive.topology == PrimitiveTopology::PointList
        && !vertex.interface.writes_point_size
    {
        return Err(invalid(
            "point-list pipelines require the vertex entry point to write PointSize",
        ));
    }
    validate_native_fixed_state(descriptor, independent_blend, depth_bias_clamp)?;

    let Some(fragment) = fragment else {
        return Ok(());
    };
    validate_interface_component_limit(
        &fragment.interface.inputs,
        fragment.interface.input_built_in_components,
        limits.max_fragment_input_components,
        "maxFragmentInputComponents",
    )?;
    for input in &fragment.interface.inputs {
        let output = vertex
            .interface
            .outputs
            .iter()
            .find(|output| output.location == input.location && output.blend_src.is_none())
            .ok_or_else(|| {
                invalid(format!(
                    "fragment input location {} is absent from the vertex outputs",
                    input.location
                ))
            })?;
        if input.ty != output.ty
            || input.interpolation != output.interpolation
            || input.sampling != output.sampling
            || input.per_primitive != output.per_primitive
        {
            return Err(invalid(format!(
                "fragment input location {} is incompatible with the vertex output",
                input.location
            )));
        }
    }
    if fragment.interface.writes_frag_depth && descriptor.depth_stencil.is_none() {
        return Err(invalid(
            "a fragment entry point that writes FragDepth requires a depth attachment",
        ));
    }
    let output_locations = validate_fragment_outputs(descriptor, fragment, limits)?;
    validate_fragment_combined_output_resources(fragment, &output_locations, limits, vendor_id)
}

fn validate_interface_component_limit(
    locations: &[ShaderLocationIo],
    built_in_components: u32,
    supported: u32,
    name: &'static str,
) -> RhiResult<()> {
    let required = locations
        .iter()
        .map(|value| u64::from(value.location) * 4 + u64::from(value.ty.components))
        .max()
        .unwrap_or(0)
        .saturating_add(u64::from(built_in_components));
    if required > u64::from(supported) {
        return Err(RhiError::LimitExceeded {
            name,
            required,
            supported: u64::from(supported),
        });
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn validate_render_shader_interfaces_for_test(
    descriptor: &RenderPipelineDescriptor,
    vertex: &NativeShaderEntry,
    fragment: Option<&NativeShaderEntry>,
    limits: &vk::PhysicalDeviceLimits,
    vendor_id: u32,
    independent_blend: bool,
    depth_bias_clamp: bool,
) -> RhiResult<()> {
    validate_render_shader_interfaces(
        descriptor,
        vertex,
        fragment,
        limits,
        vendor_id,
        independent_blend,
        depth_bias_clamp,
    )
}

fn validate_vertex_inputs(
    descriptor: &RenderPipelineDescriptor,
    vertex: &NativeShaderEntry,
    limits: &vk::PhysicalDeviceLimits,
) -> RhiResult<()> {
    for input in &vertex.interface.inputs {
        let attribute = descriptor
            .vertex
            .buffers
            .iter()
            .flat_map(|buffer| &buffer.attributes)
            .find(|attribute| attribute.shader_location == input.location)
            .ok_or_else(|| {
                invalid(format!(
                    "vertex input location {} has no vertex attribute",
                    input.location
                ))
            })?;
        if input.ty.scalar != vertex_format_scalar(attribute.format) {
            return Err(invalid(format!(
                "vertex attribute location {} has an incompatible scalar type",
                input.location
            )));
        }
    }
    for attribute in descriptor
        .vertex
        .buffers
        .iter()
        .flat_map(|buffer| &buffer.attributes)
    {
        if attribute.shader_location >= limits.max_vertex_input_attributes {
            return Err(RhiError::LimitExceeded {
                name: "maxVertexInputAttributes",
                required: u64::from(attribute.shader_location) + 1,
                supported: u64::from(limits.max_vertex_input_attributes),
            });
        }
        if attribute.offset > u64::from(limits.max_vertex_input_attribute_offset) {
            return Err(RhiError::LimitExceeded {
                name: "maxVertexInputAttributeOffset",
                required: attribute.offset,
                supported: u64::from(limits.max_vertex_input_attribute_offset),
            });
        }
    }
    Ok(())
}

pub(super) fn validate_vertex_format_features(
    descriptor: &RenderPipelineDescriptor,
    mut properties_for: impl FnMut(vk::Format) -> vk::FormatProperties,
) -> RhiResult<()> {
    for attribute in descriptor
        .vertex
        .buffers
        .iter()
        .flat_map(|buffer| &buffer.attributes)
    {
        let native = super::pipeline_mappings::vertex_format(attribute.format);
        if !properties_for(native)
            .buffer_features
            .contains(vk::FormatFeatureFlags::VERTEX_BUFFER)
        {
            return Err(invalid(format!(
                "vertex attribute format {:?} is unsupported by Vulkan",
                attribute.format
            )));
        }
    }
    Ok(())
}

fn validate_fragment_outputs(
    descriptor: &RenderPipelineDescriptor,
    fragment: &NativeShaderEntry,
    limits: &vk::PhysicalDeviceLimits,
) -> RhiResult<BTreeSet<u32>> {
    let output_locations = fragment
        .interface
        .outputs
        .iter()
        .map(|output| output.location)
        .collect::<BTreeSet<_>>();
    let required_output_slots = output_locations
        .last()
        .map_or(0, |location| u64::from(*location).saturating_add(1));
    if required_output_slots > u64::from(limits.max_fragment_output_attachments) {
        return Err(RhiError::LimitExceeded {
            name: "maxFragmentOutputAttachments",
            required: required_output_slots,
            supported: u64::from(limits.max_fragment_output_attachments),
        });
    }
    let targets = descriptor
        .fragment
        .as_ref()
        .map_or(&[][..], |state| state.targets.as_slice());
    for output in &fragment.interface.outputs {
        let Some(Some(target)) = targets.get(output.location as usize) else {
            continue;
        };
        let expected = color_target_type(target.format)?;
        if expected.scalar.kind != output.ty.scalar.kind
            || expected.scalar.width > output.ty.scalar.width
            || expected.components > output.ty.components
        {
            return Err(invalid(format!(
                "fragment output location {} is incompatible with color format {:?}",
                output.location, target.format
            )));
        }
    }

    let dual_source = targets
        .iter()
        .flatten()
        .any(|target| target.blend.is_some_and(uses_dual_source));
    if dual_source && (targets.len() != 1 || !fragment.interface.dual_source_blending) {
        return Err(invalid(
            "dual-source blending requires one color target and two fragment outputs",
        ));
    }
    if descriptor.multisample.alpha_to_coverage_enabled
        && !fragment.interface.outputs.iter().any(|output| {
            output.location == 0
                && output.blend_src.unwrap_or(0) == 0
                && output.ty.scalar == super::shader_interfaces::ShaderScalar::F32
                && output.ty.components == 4
        })
    {
        return Err(invalid(
            "alpha-to-coverage requires a vec4<f32> fragment output at location 0",
        ));
    }
    Ok(output_locations)
}

fn validate_fragment_combined_output_resources(
    fragment: &NativeShaderEntry,
    output_locations: &BTreeSet<u32>,
    limits: &vk::PhysicalDeviceLimits,
    vendor_id: u32,
) -> RhiResult<()> {
    if matches!(vendor_id, 0x8086 | 0x10de | 0x1002 | 0x1010) {
        return Ok(());
    }
    let storage_resources = fragment
        .bindings
        .iter()
        .filter(|binding| {
            matches!(
                binding.ty,
                ShaderBindingType::Buffer {
                    ty: BufferBindingType::Storage { .. },
                    ..
                } | ShaderBindingType::StorageTexture { .. }
            )
        })
        .count() as u64;
    let required = storage_resources.saturating_add(output_locations.len() as u64);
    if required > u64::from(limits.max_fragment_combined_output_resources) {
        return Err(RhiError::LimitExceeded {
            name: "maxFragmentCombinedOutputResources",
            required,
            supported: u64::from(limits.max_fragment_combined_output_resources),
        });
    }
    Ok(())
}

fn validate_native_fixed_state(
    descriptor: &RenderPipelineDescriptor,
    independent_blend: bool,
    depth_bias_clamp: bool,
) -> RhiResult<()> {
    for component in descriptor
        .fragment
        .iter()
        .flat_map(|fragment| &fragment.targets)
        .flatten()
        .filter_map(|target| target.blend)
        .flat_map(|blend| [blend.color, blend.alpha])
    {
        if matches!(
            component.operation,
            BlendOperation::Min | BlendOperation::Max
        ) && (component.src_factor != BlendFactor::One
            || component.dst_factor != BlendFactor::One)
        {
            return Err(invalid(
                "Vulkan min/max blend operations require One source and destination factors",
            ));
        }
    }
    if !independent_blend {
        let mut active = descriptor
            .fragment
            .iter()
            .flat_map(|fragment| &fragment.targets)
            .flatten();
        if let Some(first) = active.next() {
            if active
                .any(|target| target.blend != first.blend || target.write_mask != first.write_mask)
            {
                return Err(invalid(
                    "Vulkan independentBlend is unavailable and color target states differ",
                ));
            }
        }
    }
    if descriptor
        .depth_stencil
        .is_some_and(|depth| depth.bias.clamp != 0.0)
        && !depth_bias_clamp
    {
        return Err(invalid(
            "Vulkan depthBiasClamp is unavailable for the requested depth bias",
        ));
    }
    Ok(())
}

fn color_target_type(format: TextureFormat) -> RhiResult<ShaderNumericType> {
    let scalar = match format.sample_class(TextureAspect::All) {
        Some(TextureSampleClass::Float) => super::shader_interfaces::ShaderScalar::F32,
        Some(TextureSampleClass::Sint) => super::shader_interfaces::ShaderScalar::I32,
        Some(TextureSampleClass::Uint) => super::shader_interfaces::ShaderScalar::U32,
        Some(TextureSampleClass::Depth) | None => {
            return Err(invalid("depth/stencil format cannot be a color target"));
        }
    };
    let components = match format {
        TextureFormat::R8Unorm
        | TextureFormat::R8Snorm
        | TextureFormat::R8Uint
        | TextureFormat::R8Sint
        | TextureFormat::R16Uint
        | TextureFormat::R16Sint
        | TextureFormat::R16Unorm
        | TextureFormat::R16Snorm
        | TextureFormat::R16Float
        | TextureFormat::R32Uint
        | TextureFormat::R32Sint
        | TextureFormat::R32Float => 1,
        TextureFormat::Rg8Unorm
        | TextureFormat::Rg8Snorm
        | TextureFormat::Rg8Uint
        | TextureFormat::Rg8Sint
        | TextureFormat::Rg16Uint
        | TextureFormat::Rg16Sint
        | TextureFormat::Rg16Unorm
        | TextureFormat::Rg16Snorm
        | TextureFormat::Rg16Float
        | TextureFormat::Rg32Uint
        | TextureFormat::Rg32Sint
        | TextureFormat::Rg32Float => 2,
        TextureFormat::Rg11b10Ufloat => 3,
        _ => 4,
    };
    Ok(ShaderNumericType { scalar, components })
}

fn vertex_format_scalar(format: VertexFormat) -> super::shader_interfaces::ShaderScalar {
    match format {
        VertexFormat::Uint8x2
        | VertexFormat::Uint8x4
        | VertexFormat::Uint16x2
        | VertexFormat::Uint16x4
        | VertexFormat::Uint32
        | VertexFormat::Uint32x2
        | VertexFormat::Uint32x3
        | VertexFormat::Uint32x4 => super::shader_interfaces::ShaderScalar::U32,
        VertexFormat::Sint8x2
        | VertexFormat::Sint8x4
        | VertexFormat::Sint16x2
        | VertexFormat::Sint16x4
        | VertexFormat::Sint32
        | VertexFormat::Sint32x2
        | VertexFormat::Sint32x3
        | VertexFormat::Sint32x4 => super::shader_interfaces::ShaderScalar::I32,
        _ => super::shader_interfaces::ShaderScalar::F32,
    }
}

fn uses_dual_source(blend: BlendState) -> bool {
    [
        blend.color.src_factor,
        blend.color.dst_factor,
        blend.alpha.src_factor,
        blend.alpha.dst_factor,
    ]
    .into_iter()
    .any(|factor| {
        matches!(
            factor,
            BlendFactor::Src1
                | BlendFactor::OneMinusSrc1
                | BlendFactor::Src1Alpha
                | BlendFactor::OneMinusSrc1Alpha
        )
    })
}

fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "render pipeline",
        reason: reason.into(),
    }
}
