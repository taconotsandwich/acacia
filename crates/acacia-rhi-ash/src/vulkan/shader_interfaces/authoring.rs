use super::*;
use crate::AshShaderError;
use acacia_rhi::{RhiError, RhiResult};

pub(crate) fn reject_component_decorations(payload: &[u8]) -> RhiResult<()> {
    let words = payload
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&word| u32::from_le_bytes(word))
        .collect::<Vec<_>>();
    let mut index = 5;
    while index < words.len() {
        let instruction = words[index];
        let word_count = usize::from((instruction >> 16) as u16);
        if word_count == 0 || index.saturating_add(word_count) > words.len() {
            return Err(rejected(AshShaderError::TruncatedSpirvInstructionStream));
        }
        let decoration_index = match instruction & 0xffff {
            opcode if opcode == spirv::Op::Decorate as u32 && word_count >= 3 => Some(index + 2),
            opcode if opcode == spirv::Op::MemberDecorate as u32 && word_count >= 4 => Some(index + 3),
            _ => None,
        };
        if decoration_index.is_some_and(|index| words[index] == spirv::Decoration::Component as u32) {
            return Err(rejected(AshShaderError::UnsupportedComponentDecoration));
        }
        index += word_count;
    }
    Ok(())
}

pub(crate) fn reflect_entry_interface(
    module: &naga::Module,
    entry: &naga::EntryPoint,
    dual_source_blending: bool,
) -> RhiResult<ShaderEntryInterface> {
    let mut interface = ShaderEntryInterface {
        dual_source_blending,
        ..Default::default()
    };
    let mut input_built_ins = Vec::new();
    let mut output_built_ins = Vec::new();
    for argument in &entry.function.arguments {
        reflect_stage_io(
            module,
            argument.ty,
            argument.binding.as_ref(),
            &mut interface.inputs,
            &mut input_built_ins,
            &mut interface.input_built_in_components,
        )?;
    }
    if let Some(result) = &entry.function.result {
        reflect_stage_io(
            module,
            result.ty,
            result.binding.as_ref(),
            &mut interface.outputs,
            &mut output_built_ins,
            &mut interface.output_built_in_components,
        )?;
    }
    interface
        .inputs
        .sort_unstable_by_key(|value| (value.location, value.blend_src));
    interface
        .outputs
        .sort_unstable_by_key(|value| (value.location, value.blend_src));
    reject_duplicate_locations(&interface.inputs)?;
    reject_duplicate_locations(&interface.outputs)?;
    interface.writes_point_size = output_built_ins.contains(&naga::BuiltIn::PointSize);
    interface.writes_frag_depth = output_built_ins.contains(&naga::BuiltIn::FragDepth);
    Ok(interface)
}

fn reflect_stage_io(
    module: &naga::Module,
    ty: naga::Handle<naga::Type>,
    binding: Option<&naga::Binding>,
    locations: &mut Vec<ShaderLocationIO>,
    built_ins: &mut Vec<naga::BuiltIn>,
    built_in_components: &mut u32,
) -> RhiResult<()> {
    match binding {
        Some(naga::Binding::BuiltIn(built_in)) => {
            built_ins.push(*built_in);
            *built_in_components = built_in_components
                .checked_add(type_component_count(module, ty)?)
                .ok_or_else(component_overflow)?;
            Ok(())
        }
        Some(naga::Binding::Location {
            location,
            interpolation,
            sampling,
            blend_src,
            per_primitive,
        }) => {
            let (scalar, components) = match module.types[ty].inner {
                naga::TypeInner::Scalar(scalar) => (scalar, 1),
                naga::TypeInner::Vector { size, scalar } => (scalar, size as u8),
                _ => {
                    return Err(rejected(AshShaderError::NonScalarOrVectorLocationIO {
                        location: *location,
                    }));
                }
            };
            locations.push(ShaderLocationIO {
                location: *location,
                blend_src: *blend_src,
                ty: ShaderNumericType {
                    scalar: reflect_scalar(scalar)?,
                    components,
                },
                interpolation: interpolation.map(reflect_interpolation),
                sampling: sampling.map(reflect_sampling),
                per_primitive: *per_primitive,
            });
            Ok(())
        }
        None => {
            let naga::TypeInner::Struct { ref members, .. } = module.types[ty].inner else {
                return Err(rejected(AshShaderError::UnboundStageIOLeaf));
            };
            for member in members {
                reflect_stage_io(
                    module,
                    member.ty,
                    member.binding.as_ref(),
                    locations,
                    built_ins,
                    built_in_components,
                )?;
            }
            Ok(())
        }
    }
}

fn type_component_count(module: &naga::Module, ty: naga::Handle<naga::Type>) -> RhiResult<u32> {
    let count = match module.types[ty].inner {
        naga::TypeInner::Scalar(scalar) => scalar_component_count(scalar),
        naga::TypeInner::Vector { size, scalar } => (size as u32)
            .checked_mul(scalar_component_count(scalar))
            .ok_or_else(component_overflow)?,
        naga::TypeInner::Matrix { columns, rows, scalar } => (columns as u32)
            .checked_mul(rows as u32)
            .and_then(|count| count.checked_mul(scalar_component_count(scalar)))
            .ok_or_else(component_overflow)?,
        naga::TypeInner::Array { base, size, .. } => {
            let naga::ArraySize::Constant(size) = size else {
                return Err(rejected(AshShaderError::UnresolvedBuiltInIOArraySize));
            };
            type_component_count(module, base)?
                .checked_mul(size.get())
                .ok_or_else(component_overflow)?
        }
        naga::TypeInner::Struct { ref members, .. } => members.iter().try_fold(0u32, |sum, member| {
            sum.checked_add(type_component_count(module, member.ty)?)
                .ok_or_else(component_overflow)
        })?,
        _ => return Err(rejected(AshShaderError::UnsupportedBuiltInIOType)),
    };
    Ok(count)
}

fn scalar_component_count(scalar: naga::Scalar) -> u32 {
    u32::from(scalar.width).div_ceil(4).max(1)
}

fn reject_duplicate_locations(values: &[ShaderLocationIO]) -> RhiResult<()> {
    if let Some(pair) = values
        .windows(2)
        .find(|pair| (pair[0].location, pair[0].blend_src) == (pair[1].location, pair[1].blend_src))
    {
        Err(rejected(AshShaderError::DuplicateStageIOLocation {
            location: pair[0].location,
            blend_src: pair[0].blend_src,
        }))
    } else {
        Ok(())
    }
}

fn component_overflow() -> RhiError {
    rejected(AshShaderError::BuiltInIOComponentCountOverflow)
}

fn rejected(error: AshShaderError) -> RhiError {
    error.into_rhi()
}

#[cfg(test)]
#[path = "../../tests/vulkan/shader_interfaces/mod.rs"]
mod tests;

fn reflect_scalar(value: naga::Scalar) -> RhiResult<ShaderScalar> {
    let kind = match value.kind {
        naga::ScalarKind::Float => ShaderScalarKind::Float,
        naga::ScalarKind::Sint => ShaderScalarKind::Sint,
        naga::ScalarKind::Uint => ShaderScalarKind::Uint,
        _ => return Err(rejected(AshShaderError::UnsupportedLocationScalarKind)),
    };
    Ok(ShaderScalar {
        kind,
        width: value.width,
    })
}

fn reflect_interpolation(value: naga::Interpolation) -> ShaderInterpolation {
    match value {
        naga::Interpolation::Perspective => ShaderInterpolation::Perspective,
        naga::Interpolation::Linear => ShaderInterpolation::Linear,
        naga::Interpolation::Flat => ShaderInterpolation::Flat,
        naga::Interpolation::PerVertex => ShaderInterpolation::PerVertex,
    }
}

fn reflect_sampling(value: naga::Sampling) -> ShaderSampling {
    match value {
        naga::Sampling::Center => ShaderSampling::Center,
        naga::Sampling::Centroid => ShaderSampling::Centroid,
        naga::Sampling::Sample => ShaderSampling::Sample,
        naga::Sampling::First => ShaderSampling::First,
        naga::Sampling::Either => ShaderSampling::Either,
    }
}
