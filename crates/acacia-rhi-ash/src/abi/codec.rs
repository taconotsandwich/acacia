mod io;

use std::collections::BTreeSet;

use acacia_rhi::{
    PipelineConstant, PipelineConstantValue, ShaderAbi, ShaderAbiEntry, ShaderEntryPointId,
    ShaderStage,
};

use super::{
    AshAbiError, AshBackendAbi, VulkanBindingMap, VulkanBufferBindingRequirement,
    VulkanEntryPointExtension, VulkanSizedBinding, VulkanTarget,
};
use io::Reader;
#[cfg(any(feature = "authoring", test))]
use io::Writer;

const MAGIC: &[u8; 4] = b"ASHA";
const MAJOR: u16 = 1;
const MINOR: u16 = 1;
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
    writer.u16(MAJOR);
    writer.u16(MINOR);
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
    let reflection = postcard::to_stdvec(&abi.reflection)
        .map_err(|error| AshAbiError::new(format!("Vulkan reflection encoding failed: {error}")))?;
    writer.count(reflection.len(), "reflection length")?;
    writer.bytes(&reflection);
    Ok(writer.finish())
}

pub fn decode_ash_backend_abi(bytes: &[u8]) -> Result<AshBackendAbi, AshAbiError> {
    let mut reader = Reader::new(bytes);
    if reader.array::<4>("magic")? != *MAGIC {
        return Err(AshAbiError::new("Vulkan ABI magic is not ASHA"));
    }
    let major = reader.u16("major version")?;
    let minor = reader.u16("minor version")?;
    if major != MAJOR || minor != MINOR {
        return Err(AshAbiError::new(format!(
            "unsupported Vulkan ABI version {major}.{minor}"
        )));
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
    let mut entry_points =
        Vec::with_capacity(reader.bounded_capacity(entry_count, ENTRY_MINIMUM_SIZE)?);
    for _ in 0..entry_count {
        entry_points.push(decode_entry(&mut reader)?);
    }
    let reflection_length = reader.count("reflection length")?;
    let (reflection, trailing) =
        postcard::take_from_bytes(reader.take(reflection_length, "reflection")?)
            .map_err(|error| AshAbiError::new(format!("invalid Vulkan reflection: {error}")))?;
    if !trailing.is_empty() {
        return Err(AshAbiError::new("trailing bytes inside Vulkan reflection"));
    }
    if !reader.is_empty() {
        return Err(AshAbiError::new("trailing bytes after Vulkan ABI"));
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
fn encode_entry(
    writer: &mut Writer,
    entry: &ShaderAbiEntry<VulkanEntryPointExtension>,
) -> Result<(), AshAbiError> {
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

fn decode_entry(
    reader: &mut Reader<'_>,
) -> Result<ShaderAbiEntry<VulkanEntryPointExtension>, AshAbiError> {
    let namespace = reader.u64("entry namespace")?;
    let local = reader.u64("entry local ID")?;
    let id = ShaderEntryPointId::new(namespace, local)
        .ok_or_else(|| AshAbiError::new("Vulkan ABI entry point ID is zero"))?;
    let stage = decode_stage(reader.u8("shader stage")?)?;
    if reader.u8("entry flags")? != 0 {
        return Err(AshAbiError::new("unknown Vulkan ABI entry flags"));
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
    let mut sized_bindings =
        Vec::with_capacity(reader.bounded_capacity(sized_binding_count, SIZED_BINDING_SIZE)?);
    for _ in 0..sized_binding_count {
        sized_bindings.push(VulkanSizedBinding {
            group: reader.u32("sized binding group")?,
            binding: reader.u32("sized binding number")?,
        });
    }
    let mut buffer_binding_requirements = Vec::with_capacity(reader.bounded_capacity(
        buffer_binding_requirement_count,
        BUFFER_BINDING_REQUIREMENT_SIZE,
    )?);
    for _ in 0..buffer_binding_requirement_count {
        buffer_binding_requirements.push(VulkanBufferBindingRequirement {
            group: reader.u32("buffer binding requirement group")?,
            binding: reader.u32("buffer binding requirement number")?,
            minimum_size: reader.u64("buffer binding requirement minimum size")?,
        });
    }
    let mut baked_constants =
        Vec::with_capacity(reader.bounded_capacity(baked_constant_count, BAKED_CONSTANT_SIZE)?);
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
            return Err(AshAbiError::new(
                "Vulkan ABI baked constant has a noncanonical value",
            ));
        }
        _ => {
            return Err(AshAbiError::new(format!(
                "unknown Vulkan baked constant type {tag}"
            )));
        }
    };
    Ok(PipelineConstant { id, value })
}

fn validate(abi: &AshBackendAbi) -> Result<(), AshAbiError> {
    // Neither version has a zero major: Vulkan starts at 1.0 and SPIR-V at 1.0. A runtime with no
    // reflector has to trust this header, so a target it cannot act on must fail loudly here.
    if abi.target.api_version[0] == 0 || abi.target.spirv_version[0] == 0 {
        return Err(AshAbiError::new(
            "Vulkan ABI target names no API or SPIR-V version",
        ));
    }
    abi.shader
        .validate_common()
        .map_err(|error| AshAbiError::new(error.to_string()))?;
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
            if extension
                .workgroup_size
                .is_none_or(|size| size.contains(&0))
            {
                return Err(AshAbiError::new(
                    "Vulkan compute entry has no valid workgroup size",
                ));
            }
        }
        ShaderStage::Vertex | ShaderStage::Fragment => {
            if extension.workgroup_size.is_some() || extension.workgroup_memory_size != 0 {
                return Err(AshAbiError::new(
                    "Vulkan render entry contains compute workgroup metadata",
                ));
            }
        }
    }
    if extension
        .push_constant_size
        .is_some_and(|size| size == 0 || !size.is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT))
    {
        return Err(AshAbiError::new(
            "Vulkan push-constant size is zero or misaligned",
        ));
    }
    if !strictly_sorted_by(&extension.bindings, |mapping| {
        (mapping.group, mapping.binding)
    }) {
        return Err(AshAbiError::new(
            "Vulkan binding maps are not in canonical logical order",
        ));
    }
    let mut descriptor_bindings = BTreeSet::new();
    if extension.bindings.iter().any(|mapping| {
        !descriptor_bindings.insert((mapping.descriptor_set, mapping.descriptor_binding))
    }) {
        return Err(AshAbiError::new(
            "Vulkan binding maps contain colliding descriptor bindings",
        ));
    }
    if !strictly_sorted_by(&extension.sized_bindings, |binding| {
        (binding.group, binding.binding)
    }) {
        return Err(AshAbiError::new(
            "Vulkan sized bindings are not in canonical logical order",
        ));
    }
    if !strictly_sorted_by(&extension.buffer_binding_requirements, |requirement| {
        (requirement.group, requirement.binding)
    }) || extension
        .buffer_binding_requirements
        .iter()
        .any(|requirement| requirement.minimum_size == 0)
    {
        return Err(AshAbiError::new(
            "Vulkan buffer binding requirements are not canonical",
        ));
    }
    if !strictly_sorted_by(&extension.baked_constants, |constant| constant.id)
        || extension
            .baked_constants
            .iter()
            .any(|constant| !constant_is_finite(constant.value))
    {
        return Err(AshAbiError::new(
            "Vulkan baked constants are not in canonical ID order or are non-finite",
        ));
    }
    validate_binding_references(extension)
}

fn validate_binding_references(extension: &VulkanEntryPointExtension) -> Result<(), AshAbiError> {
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
    if !required_bindings.is_subset(&mapped_bindings) {
        return Err(AshAbiError::new(
            "Vulkan buffer binding requirement does not reference a mapped binding",
        ));
    }
    if extension
        .sized_bindings
        .iter()
        .any(|binding| !required_bindings.contains(&(binding.group, binding.binding)))
    {
        return Err(AshAbiError::new(
            "Vulkan sized binding does not reference a required buffer binding",
        ));
    }
    Ok(())
}

fn constant_is_finite(value: PipelineConstantValue) -> bool {
    match value {
        PipelineConstantValue::F16(bits) => bits & 0x7c00 != 0x7c00,
        PipelineConstantValue::F32(value) => value.is_finite(),
        PipelineConstantValue::Bool(_)
        | PipelineConstantValue::I32(_)
        | PipelineConstantValue::U32(_) => true,
    }
}

fn validate_encoded_name_length(value: &str, field: &str) -> Result<(), AshAbiError> {
    if value.len() > u16::MAX as usize {
        Err(AshAbiError::new(format!(
            "Vulkan ABI {field} is too long to encode"
        )))
    } else {
        Ok(())
    }
}

fn strictly_sorted_by<T, K: Ord>(values: &[T], key: impl Fn(&T) -> K) -> bool {
    values.windows(2).all(|pair| key(&pair[0]) < key(&pair[1]))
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
        _ => Err(AshAbiError::new(format!(
            "unknown Vulkan shader stage {value}"
        ))),
    }
}

#[cfg(test)]
#[path = "../tests/abi/codec/mod.rs"]
mod tests;
