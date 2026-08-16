use acacia_rhi::{RhiError, RhiResult};

#[derive(Debug, Clone, Default)]
pub(super) struct ShaderEntryInterface {
    pub inputs: Vec<ShaderLocationIo>,
    pub outputs: Vec<ShaderLocationIo>,
    pub input_built_ins: Vec<naga::BuiltIn>,
    pub output_built_ins: Vec<naga::BuiltIn>,
    pub input_built_in_components: u32,
    pub output_built_in_components: u32,
    pub dual_source_blending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ShaderLocationIo {
    pub location: u32,
    pub blend_src: Option<u32>,
    pub ty: ShaderNumericType,
    pub interpolation: Option<naga::Interpolation>,
    pub sampling: Option<naga::Sampling>,
    pub per_primitive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ShaderNumericType {
    pub scalar: naga::Scalar,
    pub components: u8,
}

pub(super) fn reject_component_decorations(payload: &[u8]) -> RhiResult<()> {
    let words = payload
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().expect("four-byte SPIR-V word")))
        .collect::<Vec<_>>();
    let mut index = 5;
    while index < words.len() {
        let instruction = words[index];
        let word_count = usize::from((instruction >> 16) as u16);
        if word_count == 0 || index.saturating_add(word_count) > words.len() {
            return Err(rejected("SPIR-V instruction stream is truncated"));
        }
        let decoration_index = match instruction & 0xffff {
            opcode if opcode == spirv::Op::Decorate as u32 && word_count >= 3 => Some(index + 2),
            opcode if opcode == spirv::Op::MemberDecorate as u32 && word_count >= 4 => {
                Some(index + 3)
            }
            _ => None,
        };
        if decoration_index.is_some_and(|index| words[index] == spirv::Decoration::Component as u32)
        {
            return Err(rejected(
                "SPIR-V Component decorations are unsupported by Vulkan reflection",
            ));
        }
        index += word_count;
    }
    Ok(())
}

pub(super) fn reflect_entry_interface(
    module: &naga::Module,
    entry: &naga::EntryPoint,
    dual_source_blending: bool,
) -> RhiResult<ShaderEntryInterface> {
    let mut interface = ShaderEntryInterface {
        dual_source_blending,
        ..Default::default()
    };
    for argument in &entry.function.arguments {
        reflect_stage_io(
            module,
            argument.ty,
            argument.binding.as_ref(),
            &mut interface.inputs,
            &mut interface.input_built_ins,
            &mut interface.input_built_in_components,
        )?;
    }
    if let Some(result) = &entry.function.result {
        reflect_stage_io(
            module,
            result.ty,
            result.binding.as_ref(),
            &mut interface.outputs,
            &mut interface.output_built_ins,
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
    interface.input_built_ins.sort_unstable();
    interface.input_built_ins.dedup();
    interface.output_built_ins.sort_unstable();
    interface.output_built_ins.dedup();
    Ok(interface)
}

fn reflect_stage_io(
    module: &naga::Module,
    ty: naga::Handle<naga::Type>,
    binding: Option<&naga::Binding>,
    locations: &mut Vec<ShaderLocationIo>,
    built_ins: &mut Vec<naga::BuiltIn>,
    built_in_components: &mut u32,
) -> RhiResult<()> {
    match binding {
        Some(naga::Binding::BuiltIn(built_in)) => {
            built_ins.push(*built_in);
            *built_in_components = built_in_components
                .checked_add(type_component_count(module, ty)?)
                .ok_or_else(|| rejected("SPIR-V built-in I/O component count overflows u32"))?;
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
                _ => return Err(rejected("SPIR-V location I/O is not a scalar or vector")),
            };
            locations.push(ShaderLocationIo {
                location: *location,
                blend_src: *blend_src,
                ty: ShaderNumericType { scalar, components },
                interpolation: *interpolation,
                sampling: *sampling,
                per_primitive: *per_primitive,
            });
            Ok(())
        }
        None => {
            let naga::TypeInner::Struct { ref members, .. } = module.types[ty].inner else {
                return Err(rejected("SPIR-V stage I/O leaf has no binding"));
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
        naga::TypeInner::Matrix {
            columns,
            rows,
            scalar,
        } => (columns as u32)
            .checked_mul(rows as u32)
            .and_then(|count| count.checked_mul(scalar_component_count(scalar)))
            .ok_or_else(component_overflow)?,
        naga::TypeInner::Array { base, size, .. } => {
            let naga::ArraySize::Constant(size) = size else {
                return Err(rejected("SPIR-V built-in I/O array size is unresolved"));
            };
            type_component_count(module, base)?
                .checked_mul(size.get())
                .ok_or_else(component_overflow)?
        }
        naga::TypeInner::Struct { ref members, .. } => {
            members.iter().try_fold(0u32, |sum, member| {
                sum.checked_add(type_component_count(module, member.ty)?)
                    .ok_or_else(component_overflow)
            })?
        }
        _ => return Err(rejected("SPIR-V built-in I/O type is unsupported")),
    };
    Ok(count)
}

fn scalar_component_count(scalar: naga::Scalar) -> u32 {
    u32::from(scalar.width).div_ceil(4).max(1)
}

fn reject_duplicate_locations(values: &[ShaderLocationIo]) -> RhiResult<()> {
    if values
        .windows(2)
        .any(|pair| (pair[0].location, pair[0].blend_src) == (pair[1].location, pair[1].blend_src))
    {
        Err(rejected("SPIR-V stage I/O locations are duplicated"))
    } else {
        Ok(())
    }
}

fn component_overflow() -> RhiError {
    rejected("SPIR-V built-in I/O component count overflows u32")
}

fn rejected(reason: impl Into<String>) -> RhiError {
    RhiError::ShaderRejected {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(instruction: &[u32]) -> Vec<u8> {
        [0x0723_0203, 0x0001_0300, 0, 2, 0]
            .into_iter()
            .chain(instruction.iter().copied())
            .flat_map(u32::to_le_bytes)
            .collect()
    }

    #[test]
    fn component_decorations_are_rejected_on_variables_and_members() {
        let decorate = payload(&[
            (4 << 16) | spirv::Op::Decorate as u32,
            1,
            spirv::Decoration::Component as u32,
            0,
        ]);
        let member_decorate = payload(&[
            (5 << 16) | spirv::Op::MemberDecorate as u32,
            1,
            0,
            spirv::Decoration::Component as u32,
            0,
        ]);
        let location = payload(&[
            (4 << 16) | spirv::Op::Decorate as u32,
            1,
            spirv::Decoration::Location as u32,
            0,
        ]);

        assert!(reject_component_decorations(&decorate).is_err());
        assert!(reject_component_decorations(&member_decorate).is_err());
        assert!(reject_component_decorations(&location).is_ok());
    }
}
