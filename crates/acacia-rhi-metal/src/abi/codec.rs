mod io;

use std::collections::BTreeSet;

use acacia_rhi::{PipelineConstant, PipelineConstantValue, ShaderAbi, ShaderAbiEntry, ShaderEntryPointId, ShaderStage};

use super::{
    MetalAbiError, MetalBackendAbi, MetalBindingMap, MetalBufferBindingRequirement, MetalEntryPointExtension,
    MetalSizedBinding, MetalTarget, MetalTargetEnvironment, MetalTargetPlatform,
};
use io::Reader;
#[cfg(any(feature = "authoring", test))]
use io::Writer;

const MAGIC: &[u8; 4] = b"MTLA";
const VERSION: u32 = 0;
const NO_SLOT: u16 = u16::MAX;
const ENTRY_MINIMUM_SIZE: usize = 68;
const BINDING_SIZE: usize = 16;
const SIZED_BINDING_SIZE: usize = 8;
const BUFFER_BINDING_REQUIREMENT_SIZE: usize = 16;
const THREADGROUP_MEMORY_LENGTH_SIZE: usize = 4;
const FUNCTION_CONSTANT_ID_SIZE: usize = 4;
const BAKED_CONSTANT_SIZE: usize = 12;

#[must_use = "encoded ABI bytes must be stored in ShaderArtifact::backend_abi"]
#[cfg(any(feature = "authoring", test))]
pub fn encode_metal_backend_abi(abi: &MetalBackendAbi) -> Result<Vec<u8>, MetalAbiError> {
    validate(abi)?;
    let mut writer = Writer::default();
    writer.bytes(MAGIC);
    writer.u32(VERSION);
    writer.u8(abi.target.platform as u8);
    writer.u8(abi.target.environment as u8);
    writer.u16(0);
    for component in abi.target.minimum_os_version {
        writer.u16(component);
    }
    writer.u16(0);
    writer.bytes(&abi.shader.interface_digest);
    writer.count(abi.shader.entry_points.len(), "entry point count")?;
    for entry in &abi.shader.entry_points {
        encode_entry(&mut writer, entry)?;
    }
    Ok(writer.finish())
}

pub fn decode_metal_backend_abi(bytes: &[u8]) -> Result<MetalBackendAbi, MetalAbiError> {
    let mut reader = Reader::new(bytes);
    let magic = reader.array::<4>("magic")?;
    if magic != *MAGIC {
        return Err(MetalAbiError::InvalidMagic {
            actual: magic,
            expected: *MAGIC,
        });
    }
    let version = reader.u32("version")?;
    if version != VERSION {
        return Err(MetalAbiError::UnsupportedVersion {
            actual: version,
            expected: VERSION,
        });
    }
    let platform = match reader.u8("target platform")? {
        1 => MetalTargetPlatform::MacOs,
        value => {
            return Err(MetalAbiError::UnknownTargetPlatform { value });
        }
    };
    let environment = match reader.u8("target environment")? {
        1 => MetalTargetEnvironment::Native,
        value => {
            return Err(MetalAbiError::UnknownTargetEnvironment { value });
        }
    };
    reader.zero_u16("header reserved field")?;
    let minimum_os_version = [
        reader.u16("minimum OS major")?,
        reader.u16("minimum OS minor")?,
        reader.u16("minimum OS patch")?,
    ];
    reader.zero_u16("target reserved field")?;
    let interface_digest = reader.array::<32>("interface digest")?;
    let entry_count = reader.count("entry point count")?;
    let mut entry_points = Vec::with_capacity(reader.bounded_capacity(entry_count, ENTRY_MINIMUM_SIZE)?);
    for _ in 0..entry_count {
        entry_points.push(decode_entry(&mut reader)?);
    }
    if !reader.is_empty() {
        return Err(MetalAbiError::TrailingBytes {
            remaining: reader.remaining_len(),
        });
    }
    let abi = MetalBackendAbi {
        target: MetalTarget {
            platform,
            environment,
            minimum_os_version,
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
fn encode_entry(writer: &mut Writer, entry: &ShaderAbiEntry<MetalEntryPointExtension>) -> Result<(), MetalAbiError> {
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
    writer.u32(extension.immediate_data_size.unwrap_or(0));
    writer.u16(extension.sizes_buffer_slot.unwrap_or(NO_SLOT));
    writer.u16(extension.immediates_buffer_slot.unwrap_or(NO_SLOT));
    writer.count(extension.bindings.len(), "binding count")?;
    writer.count(extension.sized_bindings.len(), "sized binding count")?;
    writer.count(
        extension.buffer_binding_requirements.len(),
        "buffer binding requirement count",
    )?;
    writer.count(extension.threadgroup_memory_lengths.len(), "threadgroup memory count")?;
    writer.count(extension.function_constant_ids.len(), "function constant count")?;
    writer.count(extension.baked_constants.len(), "baked constant count")?;
    writer.string(&extension.logical_entry_point, "logical entry point")?;
    writer.string(&entry.emitted_symbol, "emitted function name")?;
    for mapping in &extension.bindings {
        writer.u32(mapping.group);
        writer.u32(mapping.binding);
        writer.u16(mapping.buffer.unwrap_or(NO_SLOT));
        writer.u16(mapping.texture.unwrap_or(NO_SLOT));
        writer.u16(mapping.sampler.unwrap_or(NO_SLOT));
        writer.u16(0);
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
    for length in &extension.threadgroup_memory_lengths {
        writer.u32(*length);
    }
    for id in &extension.function_constant_ids {
        writer.u32(*id);
    }
    for constant in &extension.baked_constants {
        encode_baked_constant(writer, *constant);
    }
    Ok(())
}

fn decode_entry(reader: &mut Reader<'_>) -> Result<ShaderAbiEntry<MetalEntryPointExtension>, MetalAbiError> {
    let namespace = reader.u64("entry namespace")?;
    let local = reader.u64("entry local ID")?;
    let id = ShaderEntryPointId::new(namespace, local).ok_or(MetalAbiError::ZeroEntryPointId { namespace, local })?;
    let stage = decode_stage(reader.u8("shader stage")?)?;
    let flags = reader.u8("entry flags")?;
    if flags != 0 {
        return Err(MetalAbiError::UnknownEntryFlags { flags });
    }
    reader.zero_u16("entry reserved field")?;
    let raw_workgroup_size = [
        reader.u32("workgroup x")?,
        reader.u32("workgroup y")?,
        reader.u32("workgroup z")?,
    ];
    let workgroup_memory_size = reader.u32("workgroup memory size")?;
    let raw_immediate_size = reader.u32("immediate data size")?;
    let sizes_buffer_slot = decode_slot(reader.u16("sizes buffer slot")?);
    let immediates_buffer_slot = decode_slot(reader.u16("immediate buffer slot")?);
    let binding_count = reader.count("binding count")?;
    let sized_binding_count = reader.count("sized binding count")?;
    let buffer_binding_requirement_count = reader.count("buffer binding requirement count")?;
    let memory_count = reader.count("threadgroup memory count")?;
    let constant_count = reader.count("function constant count")?;
    let baked_constant_count = reader.count("baked constant count")?;
    let logical_entry_point = reader.string("logical entry point")?;
    let emitted_symbol = reader.string("emitted function name")?;
    let mut bindings = Vec::with_capacity(reader.bounded_capacity(binding_count, BINDING_SIZE)?);
    for _ in 0..binding_count {
        bindings.push(MetalBindingMap {
            group: reader.u32("binding group")?,
            binding: reader.u32("binding number")?,
            buffer: decode_slot(reader.u16("binding buffer slot")?),
            texture: decode_slot(reader.u16("binding texture slot")?),
            sampler: decode_slot(reader.u16("binding sampler slot")?),
        });
        reader.zero_u16("binding reserved field")?;
    }
    let mut sized_bindings = Vec::with_capacity(reader.bounded_capacity(sized_binding_count, SIZED_BINDING_SIZE)?);
    for _ in 0..sized_binding_count {
        sized_bindings.push(MetalSizedBinding {
            group: reader.u32("sized binding group")?,
            binding: reader.u32("sized binding number")?,
        });
    }
    let mut buffer_binding_requirements =
        Vec::with_capacity(reader.bounded_capacity(buffer_binding_requirement_count, BUFFER_BINDING_REQUIREMENT_SIZE)?);
    for _ in 0..buffer_binding_requirement_count {
        buffer_binding_requirements.push(MetalBufferBindingRequirement {
            group: reader.u32("buffer binding requirement group")?,
            binding: reader.u32("buffer binding requirement number")?,
            minimum_size: reader.u64("buffer binding requirement minimum size")?,
        });
    }
    let mut threadgroup_memory_lengths =
        Vec::with_capacity(reader.bounded_capacity(memory_count, THREADGROUP_MEMORY_LENGTH_SIZE)?);
    for _ in 0..memory_count {
        threadgroup_memory_lengths.push(reader.u32("threadgroup memory length")?);
    }
    let mut function_constant_ids =
        Vec::with_capacity(reader.bounded_capacity(constant_count, FUNCTION_CONSTANT_ID_SIZE)?);
    for _ in 0..constant_count {
        function_constant_ids.push(reader.u32("function constant ID")?);
    }
    let mut baked_constants = Vec::with_capacity(reader.bounded_capacity(baked_constant_count, BAKED_CONSTANT_SIZE)?);
    for _ in 0..baked_constant_count {
        baked_constants.push(decode_baked_constant(reader)?);
    }
    Ok(ShaderAbiEntry {
        id,
        stage,
        emitted_symbol,
        extension: MetalEntryPointExtension {
            logical_entry_point,
            workgroup_size: (raw_workgroup_size != [0; 3]).then_some(raw_workgroup_size),
            workgroup_memory_size,
            threadgroup_memory_lengths,
            immediate_data_size: (raw_immediate_size != 0).then_some(raw_immediate_size),
            sizes_buffer_slot,
            immediates_buffer_slot,
            bindings,
            sized_bindings,
            buffer_binding_requirements,
            function_constant_ids,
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

fn decode_baked_constant(reader: &mut Reader<'_>) -> Result<PipelineConstant, MetalAbiError> {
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
            return Err(MetalAbiError::NonCanonicalBakedConstant { id, tag, bits });
        }
        _ => {
            return Err(MetalAbiError::UnknownBakedConstantType { id, tag });
        }
    };
    Ok(PipelineConstant { id, value })
}

fn validate(abi: &MetalBackendAbi) -> Result<(), MetalAbiError> {
    abi.shader.validate_common().map_err(MetalAbiError::InvalidShaderAbi)?;
    let mut logical_entries = BTreeSet::new();
    for entry in &abi.shader.entry_points {
        let extension = &entry.extension;
        validate_name(&extension.logical_entry_point, "logical entry point")?;
        validate_encoded_name_length(&entry.emitted_symbol, "emitted function name")?;
        if !logical_entries.insert((stage_tag(entry.stage), extension.logical_entry_point.as_str())) {
            return Err(MetalAbiError::DuplicateLogicalEntryPoint {
                stage: entry.stage,
                name: extension.logical_entry_point.clone(),
            });
        }
        validate_entry(entry)?;
    }
    Ok(())
}

fn validate_entry(entry: &ShaderAbiEntry<MetalEntryPointExtension>) -> Result<(), MetalAbiError> {
    let extension = &entry.extension;
    match entry.stage {
        ShaderStage::Compute => {
            if extension.workgroup_size.is_none_or(|size| size.contains(&0)) {
                return Err(MetalAbiError::ComputeWorkgroupSizeMissingOrZero {
                    entry: entry.id,
                    workgroup_size: extension.workgroup_size,
                });
            }
        }
        ShaderStage::Vertex | ShaderStage::Fragment => {
            if extension.workgroup_size.is_some()
                || extension.workgroup_memory_size != 0
                || !extension.threadgroup_memory_lengths.is_empty()
            {
                return Err(MetalAbiError::RenderEntryHasWorkgroupMetadata {
                    entry: entry.id,
                    stage: entry.stage,
                    workgroup_size: extension.workgroup_size,
                    workgroup_memory_size: extension.workgroup_memory_size,
                    threadgroup_memory_count: extension.threadgroup_memory_lengths.len(),
                });
            }
        }
    }
    if let Some(index) = extension
        .threadgroup_memory_lengths
        .iter()
        .position(|length| *length == 0)
    {
        return Err(MetalAbiError::ZeroThreadgroupMemoryLength { entry: entry.id, index });
    }
    if extension.threadgroup_memory_lengths.len() > 31 {
        return Err(MetalAbiError::ThreadgroupMemoryCountExceedsLimit {
            entry: entry.id,
            count: extension.threadgroup_memory_lengths.len(),
            max: 31,
        });
    }
    if extension
        .threadgroup_memory_lengths
        .iter()
        .try_fold(0u32, |total, length| total.checked_add(*length))
        .is_none_or(|dynamic| dynamic > extension.workgroup_memory_size)
    {
        return Err(MetalAbiError::ThreadgroupMemoryExceedsWorkgroupMemory {
            entry: entry.id,
            workgroup_memory_size: extension.workgroup_memory_size,
        });
    }
    if let Some(size) = extension.immediate_data_size
        && (size == 0 || !size.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT))
    {
        return Err(MetalAbiError::InvalidImmediateDataSize {
            entry: entry.id,
            size,
            alignment: acacia_rhi::IMMEDIATE_DATA_ALIGNMENT,
        });
    }
    if extension.immediate_data_size.is_some() != extension.immediates_buffer_slot.is_some() {
        return Err(MetalAbiError::ImmediateDataSlotMismatch {
            entry: entry.id,
            size: extension.immediate_data_size,
            slot: extension.immediates_buffer_slot,
        });
    }
    if extension.sized_bindings.is_empty() == extension.sizes_buffer_slot.is_some() {
        return Err(MetalAbiError::SizedBindingsSlotMismatch {
            entry: entry.id,
            sized_binding_count: extension.sized_bindings.len(),
            slot: extension.sizes_buffer_slot,
        });
    }
    for pair in extension.bindings.windows(2) {
        let previous = (pair[0].group, pair[0].binding);
        let current = (pair[1].group, pair[1].binding);
        if previous >= current {
            return Err(MetalAbiError::BindingMapsNotCanonicalOrder {
                entry: entry.id,
                previous,
                current,
            });
        }
    }
    let mut sized_binding_keys = BTreeSet::new();
    for binding in &extension.sized_bindings {
        if !sized_binding_keys.insert((binding.group, binding.binding)) {
            return Err(MetalAbiError::DuplicateSizedBinding {
                entry: entry.id,
                group: binding.group,
                binding: binding.binding,
            });
        }
    }
    for pair in extension.buffer_binding_requirements.windows(2) {
        let previous = (pair[0].group, pair[0].binding);
        let current = (pair[1].group, pair[1].binding);
        if previous >= current {
            return Err(MetalAbiError::BufferBindingRequirementsNotCanonicalOrder {
                entry: entry.id,
                previous,
                current,
            });
        }
    }
    for requirement in &extension.buffer_binding_requirements {
        if requirement.minimum_size == 0 {
            return Err(MetalAbiError::ZeroBufferBindingRequirementSize {
                entry: entry.id,
                group: requirement.group,
                binding: requirement.binding,
            });
        }
    }
    for pair in extension.function_constant_ids.windows(2) {
        if pair[0] >= pair[1] {
            return Err(MetalAbiError::FunctionConstantsNotCanonicalOrder {
                entry: entry.id,
                previous: pair[0],
                current: pair[1],
            });
        }
    }
    for pair in extension.baked_constants.windows(2) {
        if pair[0].id >= pair[1].id {
            return Err(MetalAbiError::BakedConstantsNotCanonicalOrder {
                entry: entry.id,
                previous: pair[0].id,
                current: pair[1].id,
            });
        }
    }
    for constant in &extension.baked_constants {
        if extension.function_constant_ids.binary_search(&constant.id).is_ok() {
            return Err(MetalAbiError::BakedConstantOverlapsFunctionConstant {
                entry: entry.id,
                id: constant.id,
            });
        }
        if !constant_is_finite(constant.value) {
            return Err(MetalAbiError::NonFiniteBakedConstant {
                entry: entry.id,
                id: constant.id,
            });
        }
    }
    validate_binding_maps(entry)
}

fn constant_is_finite(value: PipelineConstantValue) -> bool {
    match value {
        PipelineConstantValue::F16(bits) => bits & 0x7c00 != 0x7c00,
        PipelineConstantValue::F32(value) => value.is_finite(),
        PipelineConstantValue::Bool(_) | PipelineConstantValue::I32(_) | PipelineConstantValue::U32(_) => true,
    }
}

fn validate_binding_maps(entry: &ShaderAbiEntry<MetalEntryPointExtension>) -> Result<(), MetalAbiError> {
    let extension = &entry.extension;
    if extension.sizes_buffer_slot == Some(NO_SLOT) {
        return Err(MetalAbiError::ReservedSlotSentinelUsed {
            entry: entry.id,
            field: "sizes buffer slot",
        });
    }
    if extension.immediates_buffer_slot == Some(NO_SLOT) {
        return Err(MetalAbiError::ReservedSlotSentinelUsed {
            entry: entry.id,
            field: "immediates buffer slot",
        });
    }
    for mapping in &extension.bindings {
        if mapping.buffer == Some(NO_SLOT) {
            return Err(MetalAbiError::ReservedSlotSentinelUsed {
                entry: entry.id,
                field: "binding buffer slot",
            });
        }
        if mapping.texture == Some(NO_SLOT) {
            return Err(MetalAbiError::ReservedSlotSentinelUsed {
                entry: entry.id,
                field: "binding texture slot",
            });
        }
        if mapping.sampler == Some(NO_SLOT) {
            return Err(MetalAbiError::ReservedSlotSentinelUsed {
                entry: entry.id,
                field: "binding sampler slot",
            });
        }
    }
    let mut buffers = BTreeSet::new();
    buffers.extend(extension.sizes_buffer_slot);
    buffers.extend(extension.immediates_buffer_slot);
    let mut textures = BTreeSet::new();
    let mut samplers = BTreeSet::new();
    for mapping in &extension.bindings {
        let class_count = usize::from(mapping.buffer.is_some())
            + usize::from(mapping.texture.is_some())
            + usize::from(mapping.sampler.is_some());
        if class_count != 1 {
            return Err(MetalAbiError::InvalidBindingSlotClassCount {
                entry: entry.id,
                group: mapping.group,
                binding: mapping.binding,
                class_count,
            });
        }
        if let Some(slot) = mapping.buffer
            && !buffers.insert(slot)
        {
            return Err(MetalAbiError::DuplicateNativeSlot {
                entry: entry.id,
                kind: "buffer",
                slot,
            });
        }
        if let Some(slot) = mapping.texture
            && !textures.insert(slot)
        {
            return Err(MetalAbiError::DuplicateNativeSlot {
                entry: entry.id,
                kind: "texture",
                slot,
            });
        }
        if let Some(slot) = mapping.sampler
            && !samplers.insert(slot)
        {
            return Err(MetalAbiError::DuplicateNativeSlot {
                entry: entry.id,
                kind: "sampler",
                slot,
            });
        }
    }
    // A sized member the entry point does not bind belongs to another entry
    // point's array and is written as zero.
    for sized in &extension.sized_bindings {
        if extension
            .bindings
            .iter()
            .any(|mapping| mapping.group == sized.group && mapping.binding == sized.binding && mapping.buffer.is_none())
        {
            return Err(MetalAbiError::SizedBindingReferencesNonBuffer {
                entry: entry.id,
                group: sized.group,
                binding: sized.binding,
            });
        }
    }
    let mapped_buffers: BTreeSet<_> = extension
        .bindings
        .iter()
        .filter(|mapping| mapping.buffer.is_some())
        .map(|mapping| (mapping.group, mapping.binding))
        .collect();
    for requirement in &extension.buffer_binding_requirements {
        if !mapped_buffers.contains(&(requirement.group, requirement.binding)) {
            return Err(MetalAbiError::UnmappedBufferBindingRequirement {
                entry: entry.id,
                group: requirement.group,
                binding: requirement.binding,
            });
        }
    }
    Ok(())
}

fn validate_name(value: &str, field: &'static str) -> Result<(), MetalAbiError> {
    if value.is_empty() {
        return Err(MetalAbiError::EmptyName { field });
    }
    if value.contains('\0') {
        return Err(MetalAbiError::NameContainsNul { field });
    }
    u16::try_from(value.len()).map_err(|source| MetalAbiError::FieldExceedsU16 { field, source })?;
    Ok(())
}

/// Emptiness and NUL bytes are already rejected by [`ShaderAbi::validate_common`]; the length
/// bound is Metal's own, because this codec writes strings with a u16 length prefix.
fn validate_encoded_name_length(value: &str, field: &'static str) -> Result<(), MetalAbiError> {
    u16::try_from(value.len()).map_err(|source| MetalAbiError::FieldExceedsU16 { field, source })?;
    Ok(())
}

const fn stage_tag(stage: ShaderStage) -> u8 {
    match stage {
        ShaderStage::Vertex => 1,
        ShaderStage::Fragment => 2,
        ShaderStage::Compute => 3,
    }
}

fn decode_stage(value: u8) -> Result<ShaderStage, MetalAbiError> {
    match value {
        1 => Ok(ShaderStage::Vertex),
        2 => Ok(ShaderStage::Fragment),
        3 => Ok(ShaderStage::Compute),
        _ => Err(MetalAbiError::UnknownShaderStage { value }),
    }
}

const fn decode_slot(value: u16) -> Option<u16> {
    if value == NO_SLOT { None } else { Some(value) }
}

#[cfg(test)]
#[path = "../tests/abi/codec/mod.rs"]
mod tests;
