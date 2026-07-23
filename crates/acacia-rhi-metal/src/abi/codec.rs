use std::collections::BTreeSet;

use acacia_rhi::{PipelineConstant, PipelineConstantValue, ShaderEntryPointId, ShaderStage};

use super::{
    MetalAbiError, MetalBackendAbi, MetalBindingMap, MetalEntryPointAbi, MetalSizedBinding,
    MetalTarget, MetalTargetEnvironment, MetalTargetPlatform,
};

const MAGIC: &[u8; 4] = b"MTLA";
const MAJOR: u16 = 2;
const MINOR: u16 = 0;
const NO_SLOT: u16 = u16::MAX;
const ENTRY_MINIMUM_SIZE: usize = 64;
const BINDING_SIZE: usize = 16;
const SIZED_BINDING_SIZE: usize = 8;
const THREADGROUP_MEMORY_LENGTH_SIZE: usize = 4;
const FUNCTION_CONSTANT_ID_SIZE: usize = 4;
const BAKED_CONSTANT_SIZE: usize = 12;

#[must_use = "encoded ABI bytes must be stored in ShaderArtifact::backend_abi"]
#[cfg(any(feature = "authoring", test))]
pub fn encode_metal_backend_abi(abi: &MetalBackendAbi) -> Result<Vec<u8>, MetalAbiError> {
    validate(abi)?;
    let mut writer = Writer::default();
    writer.bytes(MAGIC);
    writer.u16(MAJOR);
    writer.u16(MINOR);
    writer.u8(abi.target.platform as u8);
    writer.u8(abi.target.environment as u8);
    writer.u16(0);
    for component in abi.target.minimum_os_version {
        writer.u16(component);
    }
    writer.u16(0);
    writer.bytes(&abi.interface_digest);
    writer.count(abi.entry_points.len(), "entry point count")?;
    for entry in &abi.entry_points {
        encode_entry(&mut writer, entry)?;
    }
    Ok(writer.output)
}

pub fn decode_metal_backend_abi(bytes: &[u8]) -> Result<MetalBackendAbi, MetalAbiError> {
    let mut reader = Reader::new(bytes);
    if reader.array::<4>("magic")? != *MAGIC {
        return Err(MetalAbiError::new("Metal ABI magic is not MTLA"));
    }
    let major = reader.u16("major version")?;
    let minor = reader.u16("minor version")?;
    if major != MAJOR || minor != MINOR {
        return Err(MetalAbiError::new(format!(
            "unsupported Metal ABI version {major}.{minor}"
        )));
    }
    let platform = match reader.u8("target platform")? {
        1 => MetalTargetPlatform::MacOs,
        value => {
            return Err(MetalAbiError::new(format!(
                "unknown Metal target platform {value}"
            )))
        }
    };
    let environment = match reader.u8("target environment")? {
        1 => MetalTargetEnvironment::Native,
        value => {
            return Err(MetalAbiError::new(format!(
                "unknown Metal target environment {value}"
            )))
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
    let mut entry_points =
        Vec::with_capacity(reader.bounded_capacity(entry_count, ENTRY_MINIMUM_SIZE)?);
    for _ in 0..entry_count {
        entry_points.push(decode_entry(&mut reader)?);
    }
    if !reader.is_empty() {
        return Err(MetalAbiError::new("trailing bytes after Metal ABI"));
    }
    let abi = MetalBackendAbi {
        target: MetalTarget {
            platform,
            environment,
            minimum_os_version,
        },
        interface_digest,
        entry_points,
    };
    validate(&abi)?;
    Ok(abi)
}

#[cfg(any(feature = "authoring", test))]
fn encode_entry(writer: &mut Writer, entry: &MetalEntryPointAbi) -> Result<(), MetalAbiError> {
    writer.u64(entry.id.namespace());
    writer.u64(entry.id.local());
    writer.u8(stage_tag(entry.stage));
    writer.u8(0);
    writer.u16(0);
    for component in entry.workgroup_size.unwrap_or([0; 3]) {
        writer.u32(component);
    }
    writer.u32(entry.workgroup_memory_size);
    writer.u32(entry.immediate_data_size.unwrap_or(0));
    writer.u16(entry.sizes_buffer_slot.unwrap_or(NO_SLOT));
    writer.u16(entry.immediates_buffer_slot.unwrap_or(NO_SLOT));
    writer.count(entry.bindings.len(), "binding count")?;
    writer.count(entry.sized_bindings.len(), "sized binding count")?;
    writer.count(
        entry.threadgroup_memory_lengths.len(),
        "threadgroup memory count",
    )?;
    writer.count(entry.function_constant_ids.len(), "function constant count")?;
    writer.count(entry.baked_constants.len(), "baked constant count")?;
    writer.string(&entry.entry_point, "logical entry point")?;
    writer.string(&entry.function_name, "emitted function name")?;
    for mapping in &entry.bindings {
        writer.u32(mapping.group);
        writer.u32(mapping.binding);
        writer.u16(mapping.buffer.unwrap_or(NO_SLOT));
        writer.u16(mapping.texture.unwrap_or(NO_SLOT));
        writer.u16(mapping.sampler.unwrap_or(NO_SLOT));
        writer.u16(0);
    }
    for sized in &entry.sized_bindings {
        writer.u32(sized.group);
        writer.u32(sized.binding);
    }
    for length in &entry.threadgroup_memory_lengths {
        writer.u32(*length);
    }
    for id in &entry.function_constant_ids {
        writer.u32(*id);
    }
    for constant in &entry.baked_constants {
        encode_baked_constant(writer, *constant);
    }
    Ok(())
}

fn decode_entry(reader: &mut Reader<'_>) -> Result<MetalEntryPointAbi, MetalAbiError> {
    let namespace = reader.u64("entry namespace")?;
    let local = reader.u64("entry local ID")?;
    let id = ShaderEntryPointId::new(namespace, local)
        .ok_or_else(|| MetalAbiError::new("Metal ABI entry point ID is zero"))?;
    let stage = decode_stage(reader.u8("shader stage")?)?;
    if reader.u8("entry flags")? != 0 {
        return Err(MetalAbiError::new("unknown Metal ABI entry flags"));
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
    let memory_count = reader.count("threadgroup memory count")?;
    let constant_count = reader.count("function constant count")?;
    let baked_constant_count = reader.count("baked constant count")?;
    let entry_point = reader.string("logical entry point")?;
    let function_name = reader.string("emitted function name")?;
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
    let mut sized_bindings =
        Vec::with_capacity(reader.bounded_capacity(sized_binding_count, SIZED_BINDING_SIZE)?);
    for _ in 0..sized_binding_count {
        sized_bindings.push(MetalSizedBinding {
            group: reader.u32("sized binding group")?,
            binding: reader.u32("sized binding number")?,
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
    let mut baked_constants =
        Vec::with_capacity(reader.bounded_capacity(baked_constant_count, BAKED_CONSTANT_SIZE)?);
    for _ in 0..baked_constant_count {
        baked_constants.push(decode_baked_constant(reader)?);
    }
    Ok(MetalEntryPointAbi {
        id,
        entry_point,
        function_name,
        stage,
        workgroup_size: (raw_workgroup_size != [0; 3]).then_some(raw_workgroup_size),
        workgroup_memory_size,
        threadgroup_memory_lengths,
        immediate_data_size: (raw_immediate_size != 0).then_some(raw_immediate_size),
        sizes_buffer_slot,
        immediates_buffer_slot,
        bindings,
        sized_bindings,
        function_constant_ids,
        baked_constants,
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
            return Err(MetalAbiError::new(
                "Metal ABI baked constant has a noncanonical value",
            ))
        }
        _ => {
            return Err(MetalAbiError::new(format!(
                "unknown Metal baked constant type {tag}"
            )))
        }
    };
    Ok(PipelineConstant { id, value })
}

fn validate(abi: &MetalBackendAbi) -> Result<(), MetalAbiError> {
    if abi.interface_digest == [0; 32] {
        return Err(MetalAbiError::new("Metal ABI interface digest is zero"));
    }
    if abi.entry_points.is_empty() {
        return Err(MetalAbiError::new("Metal ABI contains no entry points"));
    }
    if !strictly_sorted_by(&abi.entry_points, |entry| entry.id) {
        return Err(MetalAbiError::new(
            "Metal ABI entry points are not in canonical ID order",
        ));
    }
    let mut logical_entries = BTreeSet::new();
    let mut emitted_names = BTreeSet::new();
    for entry in &abi.entry_points {
        validate_name(&entry.entry_point, "logical entry point")?;
        validate_name(&entry.function_name, "emitted function name")?;
        if !logical_entries.insert((stage_tag(entry.stage), entry.entry_point.as_str())) {
            return Err(MetalAbiError::new(
                "Metal ABI contains a duplicate logical entry point",
            ));
        }
        if !emitted_names.insert(entry.function_name.as_str()) {
            return Err(MetalAbiError::new(
                "Metal ABI contains a duplicate emitted function name",
            ));
        }
        validate_entry(entry)?;
    }
    Ok(())
}

fn validate_entry(entry: &MetalEntryPointAbi) -> Result<(), MetalAbiError> {
    match entry.stage {
        ShaderStage::Compute => {
            if entry.workgroup_size.is_none_or(|size| size.contains(&0)) {
                return Err(MetalAbiError::new(
                    "Metal compute entry has no valid workgroup size",
                ));
            }
        }
        ShaderStage::Vertex | ShaderStage::Fragment => {
            if entry.workgroup_size.is_some()
                || entry.workgroup_memory_size != 0
                || !entry.threadgroup_memory_lengths.is_empty()
            {
                return Err(MetalAbiError::new(
                    "Metal render entry contains compute workgroup metadata",
                ));
            }
        }
    }
    if entry.threadgroup_memory_lengths.contains(&0)
        || entry.threadgroup_memory_lengths.len() > 31
        || entry
            .threadgroup_memory_lengths
            .iter()
            .try_fold(0u32, |total, length| total.checked_add(*length))
            .is_none_or(|dynamic| dynamic > entry.workgroup_memory_size)
    {
        return Err(MetalAbiError::new(
            "Metal threadgroup memory metadata is invalid",
        ));
    }
    if entry
        .immediate_data_size
        .is_some_and(|size| size == 0 || !size.is_multiple_of(4))
        || entry.immediate_data_size.is_some() != entry.immediates_buffer_slot.is_some()
    {
        return Err(MetalAbiError::new(
            "Metal immediate-data size and slot are inconsistent",
        ));
    }
    if entry.sized_bindings.is_empty() == entry.sizes_buffer_slot.is_some() {
        return Err(MetalAbiError::new(
            "Metal sized bindings and sizes buffer slot are inconsistent",
        ));
    }
    if !strictly_sorted_by(&entry.bindings, |mapping| (mapping.group, mapping.binding)) {
        return Err(MetalAbiError::new(
            "Metal binding maps are not in canonical logical order",
        ));
    }
    let sized_binding_keys: BTreeSet<_> = entry
        .sized_bindings
        .iter()
        .map(|binding| (binding.group, binding.binding))
        .collect();
    if sized_binding_keys.len() != entry.sized_bindings.len() {
        return Err(MetalAbiError::new(
            "Metal sized bindings contain duplicate logical bindings",
        ));
    }
    if !entry
        .function_constant_ids
        .windows(2)
        .all(|pair| pair[0] < pair[1])
    {
        return Err(MetalAbiError::new(
            "Metal function constants are not in canonical ID order",
        ));
    }
    if !strictly_sorted_by(&entry.baked_constants, |constant| constant.id)
        || entry.baked_constants.iter().any(|constant| {
            entry
                .function_constant_ids
                .binary_search(&constant.id)
                .is_ok()
        })
        || entry
            .baked_constants
            .iter()
            .any(|constant| !constant_is_finite(constant.value))
    {
        return Err(MetalAbiError::new(
            "Metal baked constants are noncanonical, overlap live constants, or are non-finite",
        ));
    }
    validate_binding_maps(entry)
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

fn validate_binding_maps(entry: &MetalEntryPointAbi) -> Result<(), MetalAbiError> {
    if entry.sizes_buffer_slot == Some(NO_SLOT)
        || entry.immediates_buffer_slot == Some(NO_SLOT)
        || entry.bindings.iter().any(|mapping| {
            mapping.buffer == Some(NO_SLOT)
                || mapping.texture == Some(NO_SLOT)
                || mapping.sampler == Some(NO_SLOT)
        })
    {
        return Err(MetalAbiError::new(
            "Metal ABI uses the reserved no-slot sentinel as a native slot",
        ));
    }
    let mut buffers = BTreeSet::new();
    buffers.extend(entry.sizes_buffer_slot);
    buffers.extend(entry.immediates_buffer_slot);
    let mut textures = BTreeSet::new();
    let mut samplers = BTreeSet::new();
    for mapping in &entry.bindings {
        let class_count = usize::from(mapping.buffer.is_some())
            + usize::from(mapping.texture.is_some())
            + usize::from(mapping.sampler.is_some());
        if class_count != 1
            || mapping.buffer.is_some_and(|slot| !buffers.insert(slot))
            || mapping.texture.is_some_and(|slot| !textures.insert(slot))
            || mapping.sampler.is_some_and(|slot| !samplers.insert(slot))
        {
            return Err(MetalAbiError::new(
                "Metal binding map has an invalid or colliding native slot",
            ));
        }
    }
    for sized in &entry.sized_bindings {
        if !entry.bindings.iter().any(|mapping| {
            mapping.group == sized.group
                && mapping.binding == sized.binding
                && mapping.buffer.is_some()
        }) {
            return Err(MetalAbiError::new(
                "Metal sized binding does not reference a mapped buffer",
            ));
        }
    }
    Ok(())
}

fn validate_name(value: &str, field: &str) -> Result<(), MetalAbiError> {
    if value.is_empty() || value.contains('\0') || value.len() > u16::MAX as usize {
        Err(MetalAbiError::new(format!(
            "Metal ABI {field} is empty, contains NUL, or is too long"
        )))
    } else {
        Ok(())
    }
}

fn strictly_sorted_by<T, K: Ord>(values: &[T], key: impl Fn(&T) -> K) -> bool {
    values.windows(2).all(|pair| key(&pair[0]) < key(&pair[1]))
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
        _ => Err(MetalAbiError::new(format!(
            "unknown Metal shader stage {value}"
        ))),
    }
}

const fn decode_slot(value: u16) -> Option<u16> {
    if value == NO_SLOT {
        None
    } else {
        Some(value)
    }
}

#[cfg(any(feature = "authoring", test))]
#[derive(Default)]
struct Writer {
    output: Vec<u8>,
}

#[cfg(any(feature = "authoring", test))]
impl Writer {
    fn bytes(&mut self, value: &[u8]) {
        self.output.extend_from_slice(value);
    }
    fn u8(&mut self, value: u8) {
        self.output.push(value);
    }
    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }
    fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }
    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    fn count(&mut self, value: usize, field: &str) -> Result<(), MetalAbiError> {
        let value = u32::try_from(value)
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} exceeds u32")))?;
        self.u32(value);
        Ok(())
    }

    fn string(&mut self, value: &str, field: &str) -> Result<(), MetalAbiError> {
        let length = u16::try_from(value.len())
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} exceeds u16")))?;
        self.u16(length);
        self.bytes(value.as_bytes());
        Ok(())
    }
}

struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }
    const fn is_empty(&self) -> bool {
        self.remaining.is_empty()
    }

    fn take(&mut self, count: usize, field: &str) -> Result<&'a [u8], MetalAbiError> {
        if count > self.remaining.len() {
            return Err(MetalAbiError::new(format!("truncated Metal ABI {field}")));
        }
        let (value, rest) = self.remaining.split_at(count);
        self.remaining = rest;
        Ok(value)
    }

    fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], MetalAbiError> {
        self.take(N, field)?
            .try_into()
            .map_err(|_| MetalAbiError::new(format!("invalid Metal ABI {field}")))
    }

    fn u8(&mut self, field: &str) -> Result<u8, MetalAbiError> {
        Ok(self.take(1, field)?[0])
    }
    fn u16(&mut self, field: &str) -> Result<u16, MetalAbiError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }
    fn u32(&mut self, field: &str) -> Result<u32, MetalAbiError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }
    fn u64(&mut self, field: &str) -> Result<u64, MetalAbiError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }
    fn count(&mut self, field: &str) -> Result<usize, MetalAbiError> {
        usize::try_from(self.u32(field)?)
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} exceeds usize")))
    }
    fn zero_u16(&mut self, field: &str) -> Result<(), MetalAbiError> {
        if self.u16(field)? == 0 {
            Ok(())
        } else {
            Err(MetalAbiError::new(format!("nonzero Metal ABI {field}")))
        }
    }
    fn zero(&mut self, count: usize, field: &str) -> Result<(), MetalAbiError> {
        if self.take(count, field)?.iter().all(|byte| *byte == 0) {
            Ok(())
        } else {
            Err(MetalAbiError::new(format!("nonzero Metal ABI {field}")))
        }
    }
    fn string(&mut self, field: &str) -> Result<String, MetalAbiError> {
        let length = usize::from(self.u16(field)?);
        let value = self.take(length, field)?;
        String::from_utf8(value.to_vec())
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} is not UTF-8")))
    }
    fn bounded_capacity(&self, count: usize, minimum_bytes: usize) -> Result<usize, MetalAbiError> {
        if count > self.remaining.len() / minimum_bytes {
            Err(MetalAbiError::new(
                "Metal ABI collection count exceeds remaining bytes",
            ))
        } else {
            Ok(count)
        }
    }
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
