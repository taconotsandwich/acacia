mod io;

use std::collections::BTreeSet;

use acacia_rhi::{PipelineConstant, PipelineConstantValue, ShaderAbi, ShaderAbiEntry, ShaderEntryPointId, ShaderStage};

use super::{
    AshAbiError, AshBackendAbi, VulkanBindingMap, VulkanBufferBindingRequirement, VulkanEntryPointExtension,
    VulkanSizedBinding, VulkanTarget,
};
use io::Reader;
#[cfg(any(feature = "authoring", test))]
use io::Writer;

const MAGIC: &[u8; 4] = b"ASHA";
const VERSION: u32 = 0;
const ENTRY_MINIMUM_SIZE: usize = 56;
const BINDING_SIZE: usize = 16;
const SIZED_BINDING_SIZE: usize = 8;
const BUFFER_BINDING_REQUIREMENT_SIZE: usize = 16;
const BAKED_CONSTANT_SIZE: usize = 12;

#[must_use = "encoded ABI bytes must be stored in ShaderArtifact::backend_abi"]
#[cfg(any(feature = "authoring", test))]
pub fn encode_ash_backend_abi(abi: &AshBackendAbi) -> Result<Vec<u8>, AshAbiError> {
    validate(abi)?;
    let mut writer = Writer::default();
    writer.bytes(MAGIC);
    writer.u32(VERSION);
    for component in abi.target.api_version {
        writer.u16(component);
    }
    for component in abi.target.spirv_version {
        writer.u16(component);
    }
    writer.u16(0);
    writer.bytes(&abi.shader.interface_digest);
    writer.count(abi.shader.entry_points.len(), "entry point count")?;
    for entry in &abi.shader.entry_points {
        encode_entry(&mut writer, entry)?;
    }
    let reflection = postcard::to_stdvec(&abi.reflection).map_err(AshAbiError::ReflectionEncode)?;
    writer.count(reflection.len(), "reflection length")?;
    writer.bytes(&reflection);
    Ok(writer.finish())
}

pub fn decode_ash_backend_abi(bytes: &[u8]) -> Result<AshBackendAbi, AshAbiError> {
    let mut reader = Reader::new(bytes);
    let magic = reader.array::<4>("magic")?;
    if magic != *MAGIC {
        return Err(AshAbiError::InvalidMagic {
            actual: magic,
            expected: *MAGIC,
        });
    }
    let version = reader.u32("version")?;
    if version != VERSION {
        return Err(AshAbiError::UnsupportedVersion {
            actual: version,
            expected: VERSION,
        });
    }
    let api_version = [
        reader.u16("Vulkan API major")?,
        reader.u16("Vulkan API minor")?,
        reader.u16("Vulkan API patch")?,
    ];
    let spirv_version = [reader.u16("SPIR-V major")?, reader.u16("SPIR-V minor")?];
    reader.zero_u16("header reserved field")?;
    let interface_digest = reader.array::<32>("interface digest")?;
    let entry_count = reader.count("entry point count")?;
    let mut entry_points = Vec::with_capacity(reader.bounded_capacity(entry_count, ENTRY_MINIMUM_SIZE)?);
    for _ in 0..entry_count {
        entry_points.push(decode_entry(&mut reader)?);
    }
    let reflection_length = reader.count("reflection length")?;
    let (reflection, trailing) = postcard::take_from_bytes(reader.take(reflection_length, "reflection")?)
        .map_err(AshAbiError::ReflectionDecode)?;
    if !trailing.is_empty() {
        return Err(AshAbiError::TrailingReflectionBytes {
            remaining: trailing.len(),
        });
    }
    if !reader.is_empty() {
        return Err(AshAbiError::TrailingBytes {
            remaining: reader.remaining_len(),
        });
    }
    let abi = AshBackendAbi {
        reflection,
        target: VulkanTarget {
            api_version,
            spirv_version,
        },
        shader: ShaderAbi {
            interface_digest,
            entry_points,
        },
    };
    validate(&abi)?;
    Ok(abi)
}

#[cfg(any(feature = "authoring", test))]
fn encode_entry(writer: &mut Writer, entry: &ShaderAbiEntry<VulkanEntryPointExtension>) -> Result<(), AshAbiError> {
    let extension = &entry.extension;
    writer.u64(entry.id.namespace());
    writer.u64(entry.id.local());
    writer.u8(stage_tag(entry.stage));
    writer.u8(0);
    writer.u16(0);
    for component in extension.workgroup_size.unwrap_or([0; 3]) {
        writer.u32(component);
    }
    writer.u32(extension.workgroup_memory_size);
    writer.u32(extension.push_constant_size.unwrap_or(0));
    writer.count(extension.bindings.len(), "binding count")?;
    writer.count(extension.sized_bindings.len(), "sized binding count")?;
    writer.count(
        extension.buffer_binding_requirements.len(),
        "buffer binding requirement count",
    )?;
    writer.count(extension.baked_constants.len(), "baked constant count")?;
    writer.string(&entry.emitted_symbol, "emitted entry point name")?;
    for mapping in &extension.bindings {
        writer.u32(mapping.group);
        writer.u32(mapping.binding);
        writer.u32(mapping.descriptor_set);
        writer.u32(mapping.descriptor_binding);
    }
    for sized in &extension.sized_bindings {
        writer.u32(sized.group);
        writer.u32(sized.binding);
    }
    for requirement in &extension.buffer_binding_requirements {
        writer.u32(requirement.group);
        writer.u32(requirement.binding);
        writer.u64(requirement.minimum_size);
    }
    for constant in &extension.baked_constants {
        encode_baked_constant(writer, *constant);
    }
    Ok(())
}

fn decode_entry(reader: &mut Reader<'_>) -> Result<ShaderAbiEntry<VulkanEntryPointExtension>, AshAbiError> {
    let namespace = reader.u64("entry namespace")?;
    let local = reader.u64("entry local ID")?;
    let id = ShaderEntryPointId::new(namespace, local).ok_or(AshAbiError::ZeroEntryPointId { namespace, local })?;
    let stage = decode_stage(reader.u8("shader stage")?)?;
    let flags = reader.u8("entry flags")?;
    if flags != 0 {
        return Err(AshAbiError::UnknownEntryFlags { flags });
    }
    reader.zero_u16("entry reserved field")?;
    let raw_workgroup_size = [
        reader.u32("workgroup x")?,
        reader.u32("workgroup y")?,
        reader.u32("workgroup z")?,
    ];
    let workgroup_memory_size = reader.u32("workgroup memory size")?;
    let raw_push_constant_size = reader.u32("push constant size")?;
    let binding_count = reader.count("binding count")?;
    let sized_binding_count = reader.count("sized binding count")?;
    let buffer_binding_requirement_count = reader.count("buffer binding requirement count")?;
    let baked_constant_count = reader.count("baked constant count")?;
    let emitted_symbol = reader.string("emitted entry point name")?;
    let mut bindings = Vec::with_capacity(reader.bounded_capacity(binding_count, BINDING_SIZE)?);
    for _ in 0..binding_count {
        bindings.push(VulkanBindingMap {
            group: reader.u32("binding group")?,
            binding: reader.u32("binding number")?,
            descriptor_set: reader.u32("descriptor set")?,
            descriptor_binding: reader.u32("descriptor binding")?,
        });
    }
    let mut sized_bindings = Vec::with_capacity(reader.bounded_capacity(sized_binding_count, SIZED_BINDING_SIZE)?);
    for _ in 0..sized_binding_count {
        sized_bindings.push(VulkanSizedBinding {
            group: reader.u32("sized binding group")?,
            binding: reader.u32("sized binding number")?,
        });
    }
    let mut buffer_binding_requirements =
        Vec::with_capacity(reader.bounded_capacity(buffer_binding_requirement_count, BUFFER_BINDING_REQUIREMENT_SIZE)?);
    for _ in 0..buffer_binding_requirement_count {
        buffer_binding_requirements.push(VulkanBufferBindingRequirement {
            group: reader.u32("buffer binding requirement group")?,
            binding: reader.u32("buffer binding requirement number")?,
            minimum_size: reader.u64("buffer binding requirement minimum size")?,
        });
    }
    let mut baked_constants = Vec::with_capacity(reader.bounded_capacity(baked_constant_count, BAKED_CONSTANT_SIZE)?);
    for _ in 0..baked_constant_count {
        baked_constants.push(decode_baked_constant(reader)?);
    }
    Ok(ShaderAbiEntry {
        id,
        stage,
        emitted_symbol,
        extension: VulkanEntryPointExtension {
            workgroup_size: (raw_workgroup_size != [0; 3]).then_some(raw_workgroup_size),
            workgroup_memory_size,
            push_constant_size: (raw_push_constant_size != 0).then_some(raw_push_constant_size),
            bindings,
            sized_bindings,
            buffer_binding_requirements,
            baked_constants,
        },
    })
}

#[cfg(any(feature = "authoring", test))]
fn encode_baked_constant(writer: &mut Writer, constant: PipelineConstant) {
    writer.u32(constant.id);
    let (tag, bits) = match constant.value {
        PipelineConstantValue::Bool(value) => (1, u32::from(value)),
        PipelineConstantValue::I32(value) => (2, value as u32),
        PipelineConstantValue::U32(value) => (3, value),
        PipelineConstantValue::F16(value) => (4, u32::from(value)),
        PipelineConstantValue::F32(value) => (5, value.to_bits()),
    };
    writer.u8(tag);
    writer.bytes(&[0; 3]);
    writer.u32(bits);
}

fn decode_baked_constant(reader: &mut Reader<'_>) -> Result<PipelineConstant, AshAbiError> {
    let id = reader.u32("baked constant ID")?;
    let tag = reader.u8("baked constant type")?;
    reader.zero(3, "baked constant reserved field")?;
    let bits = reader.u32("baked constant value")?;
    let value = match tag {
        1 if bits <= 1 => PipelineConstantValue::Bool(bits != 0),
        2 => PipelineConstantValue::I32(bits as i32),
        3 => PipelineConstantValue::U32(bits),
        4 if bits <= u32::from(u16::MAX) => PipelineConstantValue::F16(bits as u16),
        5 => PipelineConstantValue::F32(f32::from_bits(bits)),
        1 | 4 => {
            return Err(AshAbiError::NonCanonicalBakedConstant { id, tag, bits });
        }
        _ => {
            return Err(AshAbiError::UnknownBakedConstantType { id, tag });
        }
    };
    Ok(PipelineConstant { id, value })
}

fn validate(abi: &AshBackendAbi) -> Result<(), AshAbiError> {
    // Neither version has a zero major: Vulkan starts at 1.0 and SPIR-V at 1.0. A runtime with no
    // reflector has to trust this header, so a target it cannot act on must fail loudly here.
    if abi.target.api_version[0] == 0 {
        return Err(AshAbiError::ZeroTargetApiVersion {
            api_version: abi.target.api_version,
        });
    }
    if abi.target.spirv_version[0] == 0 {
        return Err(AshAbiError::ZeroTargetSpirvVersion {
            spirv_version: abi.target.spirv_version,
        });
    }
    abi.shader.validate_common().map_err(AshAbiError::InvalidShaderAbi)?;
    for entry in &abi.shader.entry_points {
        validate_encoded_name_length(&entry.emitted_symbol, "emitted entry point name")?;
        validate_entry(entry)?;
    }
    abi.reflection.validate(&abi.shader)?;
    Ok(())
}

fn validate_entry(entry: &ShaderAbiEntry<VulkanEntryPointExtension>) -> Result<(), AshAbiError> {
    let extension = &entry.extension;
    match entry.stage {
        ShaderStage::Compute => {
            if extension.workgroup_size.is_none_or(|size| size.contains(&0)) {
                return Err(AshAbiError::ComputeWorkgroupSizeMissingOrZero {
                    entry: entry.id,
                    workgroup_size: extension.workgroup_size,
                });
            }
        }
        ShaderStage::Vertex | ShaderStage::Fragment => {
            if extension.workgroup_size.is_some() || extension.workgroup_memory_size != 0 {
                return Err(AshAbiError::RenderEntryHasWorkgroupMetadata {
                    entry: entry.id,
                    stage: entry.stage,
                    workgroup_size: extension.workgroup_size,
                    workgroup_memory_size: extension.workgroup_memory_size,
                });
            }
        }
    }
    if let Some(size) = extension.push_constant_size
        && (size == 0 || !size.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT))
    {
        return Err(AshAbiError::InvalidPushConstantSize {
            entry: entry.id,
            size,
            alignment: acacia_rhi::IMMEDIATE_DATA_ALIGNMENT,
        });
    }
    for pair in extension.bindings.windows(2) {
        let previous = (pair[0].group, pair[0].binding);
        let current = (pair[1].group, pair[1].binding);
        if previous >= current {
            return Err(AshAbiError::BindingMapsNotCanonicalOrder {
                entry: entry.id,
                previous,
                current,
            });
        }
    }
    let mut descriptor_bindings = BTreeSet::new();
    for mapping in &extension.bindings {
        if !descriptor_bindings.insert((mapping.descriptor_set, mapping.descriptor_binding)) {
            return Err(AshAbiError::DuplicateDescriptorBinding {
                entry: entry.id,
                descriptor_set: mapping.descriptor_set,
                descriptor_binding: mapping.descriptor_binding,
            });
        }
    }
    for pair in extension.sized_bindings.windows(2) {
        let previous = (pair[0].group, pair[0].binding);
        let current = (pair[1].group, pair[1].binding);
        if previous >= current {
            return Err(AshAbiError::SizedBindingsNotCanonicalOrder {
                entry: entry.id,
                previous,
                current,
            });
        }
    }
    for pair in extension.buffer_binding_requirements.windows(2) {
        let previous = (pair[0].group, pair[0].binding);
        let current = (pair[1].group, pair[1].binding);
        if previous >= current {
            return Err(AshAbiError::BufferBindingRequirementsNotCanonicalOrder {
                entry: entry.id,
                previous,
                current,
            });
        }
    }
    for requirement in &extension.buffer_binding_requirements {
        if requirement.minimum_size == 0 {
            return Err(AshAbiError::ZeroBufferBindingRequirementSize {
                entry: entry.id,
                group: requirement.group,
                binding: requirement.binding,
            });
        }
    }
    for pair in extension.baked_constants.windows(2) {
        if pair[0].id >= pair[1].id {
            return Err(AshAbiError::BakedConstantsNotCanonicalOrder {
                entry: entry.id,
                previous: pair[0].id,
                current: pair[1].id,
            });
        }
    }
    for constant in &extension.baked_constants {
        if !constant_is_finite(constant.value) {
            return Err(AshAbiError::NonFiniteBakedConstant {
                entry: entry.id,
                id: constant.id,
            });
        }
    }
    validate_binding_references(entry.id, extension)
}

fn validate_binding_references(
    entry: ShaderEntryPointId,
    extension: &VulkanEntryPointExtension,
) -> Result<(), AshAbiError> {
    let mapped_bindings = extension
        .bindings
        .iter()
        .map(|mapping| (mapping.group, mapping.binding))
        .collect::<BTreeSet<_>>();
    let required_bindings = extension
        .buffer_binding_requirements
        .iter()
        .map(|requirement| (requirement.group, requirement.binding))
        .collect::<BTreeSet<_>>();
    for &(group, binding) in &required_bindings {
        if !mapped_bindings.contains(&(group, binding)) {
            return Err(AshAbiError::UnmappedBufferBindingRequirement { entry, group, binding });
        }
    }
    for binding in &extension.sized_bindings {
        if !required_bindings.contains(&(binding.group, binding.binding)) {
            return Err(AshAbiError::SizedBindingMissingBufferRequirement {
                entry,
                group: binding.group,
                binding: binding.binding,
            });
        }
    }
    Ok(())
}

fn constant_is_finite(value: PipelineConstantValue) -> bool {
    match value {
        PipelineConstantValue::F16(bits) => bits & 0x7c00 != 0x7c00,
        PipelineConstantValue::F32(value) => value.is_finite(),
        PipelineConstantValue::Bool(_) | PipelineConstantValue::I32(_) | PipelineConstantValue::U32(_) => true,
    }
}

fn validate_encoded_name_length(value: &str, field: &'static str) -> Result<(), AshAbiError> {
    u16::try_from(value.len()).map_err(|source| AshAbiError::FieldExceedsU16 { field, source })?;
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
const fn stage_tag(stage: ShaderStage) -> u8 {
    match stage {
        ShaderStage::Vertex => 1,
        ShaderStage::Fragment => 2,
        ShaderStage::Compute => 3,
    }
}

fn decode_stage(value: u8) -> Result<ShaderStage, AshAbiError> {
    match value {
        1 => Ok(ShaderStage::Vertex),
        2 => Ok(ShaderStage::Fragment),
        3 => Ok(ShaderStage::Compute),
        _ => Err(AshAbiError::UnknownShaderStage { value }),
    }
}

#[cfg(test)]
#[path = "../tests/abi/codec/mod.rs"]
mod tests;
