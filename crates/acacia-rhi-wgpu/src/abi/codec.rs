use std::collections::BTreeSet;

use acacia_rhi::{ShaderAbiCore, ShaderAbiEntry, ShaderEntryPointId, ShaderStage, ShaderStages};

use super::{WgpuAbiError, WgpuBackendAbi, WgpuOverrideMap};
use crate::WGPU_SHADER_ABI_VERSION;

const MAGIC: &[u8; 4] = b"WGPA";
/// The major version of the wgpu crate the workspace pins, not an acacia format version.
const WGPU_API_MAJOR: u16 = 30;

#[must_use = "encoded ABI bytes must be stored in ShaderArtifact::backend_abi"]
#[cfg(any(feature = "authoring", test))]
pub fn encode_wgpu_backend_abi(abi: &WgpuBackendAbi) -> Result<Vec<u8>, WgpuAbiError> {
    validate(abi)?;
    let mut writer = Writer::default();
    writer.bytes(MAGIC);
    writer.u32(WGPU_SHADER_ABI_VERSION);
    writer.u16(WGPU_API_MAJOR);
    writer.u16(0);
    writer.bytes(&abi.shader.interface_digest);
    writer.count(abi.shader.entry_points.len(), "entry point count")?;
    for entry in &abi.shader.entry_points {
        writer.u64(entry.id.namespace());
        writer.u64(entry.id.local());
        writer.u8(stage_tag(entry.stage));
        writer.bytes(&[0; 3]);
        writer.string(&entry.emitted_symbol, "entry point emitted name")?;
    }
    writer.count(abi.overrides.len(), "override count")?;
    for mapping in &abi.overrides {
        writer.u32(mapping.logical_id);
        writer.string(&mapping.emitted_name, "override emitted name")?;
    }
    writer.u32(abi.immediate_data_size);
    writer.u8(abi.immediate_stages.bits());
    writer.bytes(&[0; 3]);
    Ok(writer.output)
}

pub fn decode_wgpu_backend_abi(bytes: &[u8]) -> Result<WgpuBackendAbi, WgpuAbiError> {
    let mut reader = Reader::new(bytes);
    let magic = reader.array::<4>("magic")?;
    if magic != *MAGIC {
        return Err(WgpuAbiError::InvalidMagic {
            actual: magic,
            expected: *MAGIC,
        });
    }
    let version = reader.u32("version")?;
    if version != WGPU_SHADER_ABI_VERSION {
        return Err(WgpuAbiError::UnsupportedVersion {
            actual: version,
            expected: WGPU_SHADER_ABI_VERSION,
        });
    }
    let api = reader.u16("wgpu API major")?;
    if api != WGPU_API_MAJOR {
        return Err(WgpuAbiError::UnsupportedApiMajor {
            actual: api,
            expected: WGPU_API_MAJOR,
        });
    }
    reader.zero(2, "header reserved field")?;
    let interface_digest = reader.array::<32>("interface digest")?;
    let entry_count = reader.count("entry point count")?;
    let mut entry_points = Vec::with_capacity(reader.bounded_capacity(entry_count, 24)?);
    for _ in 0..entry_count {
        let namespace = reader.u64("entry namespace")?;
        let local = reader.u64("entry local ID")?;
        let id =
            ShaderEntryPointId::new(namespace, local).ok_or(WgpuAbiError::ZeroEntryPointId { namespace, local })?;
        let stage = decode_stage(reader.u8("entry stage")?)?;
        reader.zero(3, "entry reserved field")?;
        let emitted_symbol = reader.string("entry point emitted name")?;
        entry_points.push(ShaderAbiEntry {
            id,
            stage,
            emitted_symbol,
            extension: (),
        });
    }
    let override_count = reader.count("override count")?;
    let mut overrides = Vec::with_capacity(reader.bounded_capacity(override_count, 8)?);
    for _ in 0..override_count {
        overrides.push(WgpuOverrideMap {
            logical_id: reader.u32("override logical ID")?,
            emitted_name: reader.string("override emitted name")?,
        });
    }
    let immediate_data_size = reader.u32("immediate data size")?;
    let stage_bits_raw = reader.u8("immediate stage bits")?;
    let immediate_stages = ShaderStages::from_bits(stage_bits_raw)
        .ok_or(WgpuAbiError::UnknownImmediateStageBits { bits: stage_bits_raw })?;
    reader.zero(3, "tail reserved field")?;
    if !reader.is_empty() {
        return Err(WgpuAbiError::TrailingBytes {
            remaining: reader.remaining.len(),
        });
    }
    let abi = WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest,
            entry_points,
        },
        overrides,
        immediate_data_size,
        immediate_stages,
    };
    validate(&abi)?;
    Ok(abi)
}

fn validate(abi: &WgpuBackendAbi) -> Result<(), WgpuAbiError> {
    abi.shader.validate_common().map_err(WgpuAbiError::InvalidShaderAbi)?;
    for pair in abi.overrides.windows(2) {
        if pair[0].logical_id >= pair[1].logical_id {
            return Err(WgpuAbiError::OverridesNotCanonicalOrder {
                previous: pair[0].logical_id,
                current: pair[1].logical_id,
            });
        }
    }
    let mut emitted_names = BTreeSet::new();
    let mut present_stages = ShaderStages::empty();
    for entry in &abi.shader.entry_points {
        validate_name(&entry.emitted_symbol, "entry point emitted name")?;
        // Uniqueness among entry points is already guaranteed by `validate_common`; the set is
        // seeded here so an override cannot collide with an entry point symbol.
        emitted_names.insert(entry.emitted_symbol.as_str());
        present_stages |= stage_bits(entry.stage);
    }
    for mapping in &abi.overrides {
        validate_name(&mapping.emitted_name, "override emitted name")?;
        if !emitted_names.insert(mapping.emitted_name.as_str()) {
            return Err(WgpuAbiError::DuplicateEmittedName {
                name: mapping.emitted_name.clone(),
            });
        }
    }
    if !abi
        .immediate_data_size
        .is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT)
    {
        return Err(WgpuAbiError::ImmediateDataMisaligned {
            size: abi.immediate_data_size,
            alignment: acacia_rhi::IMMEDIATE_DATA_ALIGNMENT,
        });
    }
    if (abi.immediate_data_size == 0) != abi.immediate_stages.is_empty() {
        return Err(WgpuAbiError::ImmediateDataPresenceMismatch {
            size: abi.immediate_data_size,
            stages: abi.immediate_stages,
        });
    }
    if !present_stages.contains(abi.immediate_stages) {
        return Err(WgpuAbiError::ImmediateDataStageNotPresent {
            immediate_stages: abi.immediate_stages,
            present_stages,
        });
    }
    Ok(())
}

fn validate_name(value: &str, field: &'static str) -> Result<(), WgpuAbiError> {
    u32::try_from(value.len()).map_err(|source| WgpuAbiError::FieldExceedsU32 { field, source })?;
    if !is_wgsl_identifier(value) {
        Err(WgpuAbiError::InvalidWgslIdentifier {
            field,
            name: value.to_string(),
        })
    } else {
        Ok(())
    }
}

fn is_wgsl_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if (first != '_' && !unicode_ident::is_xid_start(first))
        || !characters.all(unicode_ident::is_xid_continue)
        || value == "_"
        || value.starts_with("__")
    {
        return false;
    }
    naga::front::wgsl::parse_str(&format!("@compute @workgroup_size(1) fn {value}() {{}}")).is_ok()
}

#[cfg(any(feature = "authoring", test))]
const fn stage_tag(stage: ShaderStage) -> u8 {
    match stage {
        ShaderStage::Vertex => 1,
        ShaderStage::Fragment => 2,
        ShaderStage::Compute => 4,
    }
}

const fn stage_bits(stage: ShaderStage) -> ShaderStages {
    match stage {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        ShaderStage::Compute => ShaderStages::COMPUTE,
    }
}

fn decode_stage(value: u8) -> Result<ShaderStage, WgpuAbiError> {
    match value {
        1 => Ok(ShaderStage::Vertex),
        2 => Ok(ShaderStage::Fragment),
        4 => Ok(ShaderStage::Compute),
        _ => Err(WgpuAbiError::UnknownShaderStage { value }),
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

    fn count(&mut self, value: usize, field: &'static str) -> Result<(), WgpuAbiError> {
        let value = u32::try_from(value).map_err(|source| WgpuAbiError::FieldExceedsU32 { field, source })?;
        self.u32(value);
        Ok(())
    }

    fn string(&mut self, value: &str, field: &'static str) -> Result<(), WgpuAbiError> {
        let length = u32::try_from(value.len()).map_err(|source| WgpuAbiError::FieldExceedsU32 { field, source })?;
        self.u32(length);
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

    fn take(&mut self, count: usize, field: &'static str) -> Result<&'a [u8], WgpuAbiError> {
        if count > self.remaining.len() {
            return Err(WgpuAbiError::TruncatedField {
                field,
                needed: count,
                remaining: self.remaining.len(),
            });
        }
        let (value, rest) = self.remaining.split_at(count);
        self.remaining = rest;
        Ok(value)
    }

    fn array<const N: usize>(&mut self, field: &'static str) -> Result<[u8; N], WgpuAbiError> {
        Ok(self.take(N, field)?.try_into().expect("take returns exactly N bytes"))
    }

    fn u8(&mut self, field: &'static str) -> Result<u8, WgpuAbiError> {
        Ok(self.take(1, field)?[0])
    }
    fn u16(&mut self, field: &'static str) -> Result<u16, WgpuAbiError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }
    fn u32(&mut self, field: &'static str) -> Result<u32, WgpuAbiError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }
    fn u64(&mut self, field: &'static str) -> Result<u64, WgpuAbiError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }
    fn count(&mut self, field: &'static str) -> Result<usize, WgpuAbiError> {
        usize::try_from(self.u32(field)?).map_err(|source| WgpuAbiError::FieldExceedsUsize { field, source })
    }
    fn zero(&mut self, count: usize, field: &'static str) -> Result<(), WgpuAbiError> {
        if self.take(count, field)?.iter().all(|byte| *byte == 0) {
            Ok(())
        } else {
            Err(WgpuAbiError::NonZeroReservedField { field })
        }
    }
    fn string(&mut self, field: &'static str) -> Result<String, WgpuAbiError> {
        let length =
            usize::try_from(self.u32(field)?).map_err(|source| WgpuAbiError::FieldExceedsUsize { field, source })?;
        String::from_utf8(self.take(length, field)?.to_vec())
            .map_err(|source| WgpuAbiError::InvalidUtf8 { field, source })
    }
    fn bounded_capacity(&self, count: usize, minimum_bytes: usize) -> Result<usize, WgpuAbiError> {
        if count > self.remaining.len() / minimum_bytes {
            Err(WgpuAbiError::CollectionCountExceedsRemainingBytes {
                count,
                minimum_entry_bytes: minimum_bytes,
                remaining: self.remaining.len(),
            })
        } else {
            Ok(count)
        }
    }
}

#[cfg(test)]
#[path = "../tests/abi/codec/mod.rs"]
mod tests;
