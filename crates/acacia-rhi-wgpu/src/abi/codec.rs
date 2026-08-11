use std::collections::BTreeSet;

use acacia_rhi::{ShaderAbiCore, ShaderAbiEntry, ShaderEntryPointId, ShaderStage, ShaderStages};

use super::{WgpuAbiError, WgpuBackendAbi, WgpuOverrideMap};

const MAGIC: &[u8; 4] = b"WGPA";
const MAJOR: u16 = 1;
const MINOR: u16 = 0;
const WGPU_API_MAJOR: u16 = 29;

#[must_use = "encoded ABI bytes must be stored in ShaderArtifact::backend_abi"]
#[cfg(any(feature = "authoring", test))]
pub fn encode_wgpu_backend_abi(abi: &WgpuBackendAbi) -> Result<Vec<u8>, WgpuAbiError> {
    validate(abi)?;
    let mut writer = Writer::default();
    writer.bytes(MAGIC);
    writer.u16(MAJOR);
    writer.u16(MINOR);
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
    if reader.array::<4>("magic")? != *MAGIC {
        return Err(WgpuAbiError::new("wgpu ABI magic is not WGPA"));
    }
    let major = reader.u16("major version")?;
    let minor = reader.u16("minor version")?;
    if major != MAJOR || minor != MINOR {
        return Err(WgpuAbiError::new(format!(
            "unsupported wgpu ABI version {major}.{minor}"
        )));
    }
    let api = reader.u16("wgpu API major")?;
    if api != WGPU_API_MAJOR {
        return Err(WgpuAbiError::new(format!(
            "wgpu ABI targets API {api}, expected {WGPU_API_MAJOR}"
        )));
    }
    reader.zero(2, "header reserved field")?;
    let interface_digest = reader.array::<32>("interface digest")?;
    let entry_count = reader.count("entry point count")?;
    let mut entry_points = Vec::with_capacity(reader.bounded_capacity(entry_count, 24)?);
    for _ in 0..entry_count {
        let namespace = reader.u64("entry namespace")?;
        let local = reader.u64("entry local ID")?;
        let id = ShaderEntryPointId::new(namespace, local)
            .ok_or_else(|| WgpuAbiError::new("wgpu ABI entry point ID is zero"))?;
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
    let immediate_stages = ShaderStages::from_bits(reader.u8("immediate stage bits")?)
        .ok_or_else(|| WgpuAbiError::new("wgpu ABI has unknown immediate stage bits"))?;
    reader.zero(3, "tail reserved field")?;
    if !reader.is_empty() {
        return Err(WgpuAbiError::new("trailing bytes after wgpu ABI"));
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
    abi.shader
        .validate_common()
        .map_err(|error| WgpuAbiError::new(error.to_string()))?;
    if !strictly_sorted_by(&abi.overrides, |mapping| mapping.logical_id) {
        return Err(WgpuAbiError::new(
            "wgpu ABI overrides are not in canonical logical ID order",
        ));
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
            return Err(WgpuAbiError::new(
                "wgpu ABI contains a duplicate emitted name",
            ));
        }
    }
    if !abi
        .immediate_data_size
        .is_multiple_of(acacia_rhi::IMMEDIATE_DATA_ALIGNMENT)
        || (abi.immediate_data_size == 0) != abi.immediate_stages.is_empty()
        || !present_stages.contains(abi.immediate_stages)
    {
        return Err(WgpuAbiError::new(
            "wgpu ABI immediate-data size or stage mask is invalid",
        ));
    }
    Ok(())
}

fn validate_name(value: &str, field: &str) -> Result<(), WgpuAbiError> {
    if value.len() > u32::MAX as usize || !is_wgsl_identifier(value) {
        Err(WgpuAbiError::new(format!(
            "wgpu ABI {field} is not a valid WGSL identifier"
        )))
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

fn strictly_sorted_by<T, K: Ord>(values: &[T], key: impl Fn(&T) -> K) -> bool {
    values.windows(2).all(|pair| key(&pair[0]) < key(&pair[1]))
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
        _ => Err(WgpuAbiError::new(format!(
            "unknown wgpu shader stage {value}"
        ))),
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

    fn count(&mut self, value: usize, field: &str) -> Result<(), WgpuAbiError> {
        let value = u32::try_from(value)
            .map_err(|_| WgpuAbiError::new(format!("wgpu ABI {field} exceeds u32")))?;
        self.u32(value);
        Ok(())
    }

    fn string(&mut self, value: &str, field: &str) -> Result<(), WgpuAbiError> {
        let length = u32::try_from(value.len())
            .map_err(|_| WgpuAbiError::new(format!("wgpu ABI {field} exceeds u32")))?;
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

    fn take(&mut self, count: usize, field: &str) -> Result<&'a [u8], WgpuAbiError> {
        if count > self.remaining.len() {
            return Err(WgpuAbiError::new(format!("truncated wgpu ABI {field}")));
        }
        let (value, rest) = self.remaining.split_at(count);
        self.remaining = rest;
        Ok(value)
    }

    fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], WgpuAbiError> {
        self.take(N, field)?
            .try_into()
            .map_err(|_| WgpuAbiError::new(format!("invalid wgpu ABI {field}")))
    }

    fn u8(&mut self, field: &str) -> Result<u8, WgpuAbiError> {
        Ok(self.take(1, field)?[0])
    }
    fn u16(&mut self, field: &str) -> Result<u16, WgpuAbiError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }
    fn u32(&mut self, field: &str) -> Result<u32, WgpuAbiError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }
    fn u64(&mut self, field: &str) -> Result<u64, WgpuAbiError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }
    fn count(&mut self, field: &str) -> Result<usize, WgpuAbiError> {
        usize::try_from(self.u32(field)?)
            .map_err(|_| WgpuAbiError::new(format!("wgpu ABI {field} exceeds usize")))
    }
    fn zero(&mut self, count: usize, field: &str) -> Result<(), WgpuAbiError> {
        if self.take(count, field)?.iter().all(|byte| *byte == 0) {
            Ok(())
        } else {
            Err(WgpuAbiError::new(format!("nonzero wgpu ABI {field}")))
        }
    }
    fn string(&mut self, field: &str) -> Result<String, WgpuAbiError> {
        let length = usize::try_from(self.u32(field)?)
            .map_err(|_| WgpuAbiError::new(format!("wgpu ABI {field} length exceeds usize")))?;
        String::from_utf8(self.take(length, field)?.to_vec())
            .map_err(|_| WgpuAbiError::new(format!("wgpu ABI {field} is not UTF-8")))
    }
    fn bounded_capacity(&self, count: usize, minimum_bytes: usize) -> Result<usize, WgpuAbiError> {
        if count > self.remaining.len() / minimum_bytes {
            Err(WgpuAbiError::new(
                "wgpu ABI collection count exceeds remaining bytes",
            ))
        } else {
            Ok(count)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> WgpuBackendAbi {
        WgpuBackendAbi {
            shader: ShaderAbiCore {
                interface_digest: [7; 32],
                entry_points: vec![
                    ShaderAbiEntry {
                        id: ShaderEntryPointId::new(1, 2).unwrap(),
                        stage: ShaderStage::Vertex,
                        emitted_symbol: "vertex_main".to_string(),
                        extension: (),
                    },
                    ShaderAbiEntry {
                        id: ShaderEntryPointId::new(1, 3).unwrap(),
                        stage: ShaderStage::Compute,
                        emitted_symbol: "compute_main".to_string(),
                        extension: (),
                    },
                ],
            },
            overrides: vec![
                WgpuOverrideMap {
                    logical_id: 0,
                    emitted_name: "first_override".to_string(),
                },
                WgpuOverrideMap {
                    logical_id: 9,
                    emitted_name: "second_override".to_string(),
                },
            ],
            immediate_data_size: 16,
            immediate_stages: ShaderStages::VERTEX | ShaderStages::COMPUTE,
        }
    }

    #[test]
    fn codec_round_trips_canonical_abi() {
        let expected = fixture();
        let encoded = encode_wgpu_backend_abi(&expected).unwrap();
        assert_eq!(&encoded[8..10], &29u16.to_le_bytes());
        assert_eq!(decode_wgpu_backend_abi(&encoded).unwrap(), expected);
    }

    #[test]
    fn decoder_rejects_wrong_api_reserved_and_trailing_bytes() {
        let encoded = encode_wgpu_backend_abi(&fixture()).unwrap();
        let mut wrong_api = encoded.clone();
        wrong_api[8..10].copy_from_slice(&27u16.to_le_bytes());
        assert!(decode_wgpu_backend_abi(&wrong_api).is_err());
        let mut reserved = encoded.clone();
        reserved[10] = 1;
        assert!(decode_wgpu_backend_abi(&reserved).is_err());
        let mut trailing = encoded;
        trailing.push(0);
        assert!(decode_wgpu_backend_abi(&trailing).is_err());
    }

    #[test]
    fn encoder_rejects_noncanonical_and_inconsistent_abi() {
        let mut abi = fixture();
        abi.shader.entry_points.reverse();
        assert!(encode_wgpu_backend_abi(&abi).is_err());
        let mut abi = fixture();
        abi.immediate_stages = ShaderStages::FRAGMENT;
        assert!(encode_wgpu_backend_abi(&abi).is_err());
        let mut abi = fixture();
        abi.shader.entry_points.clear();
        assert!(encode_wgpu_backend_abi(&abi).is_err());
    }

    #[test]
    fn encoder_rejects_invalid_and_reserved_wgsl_names() {
        for name in [
            "",
            "has space",
            "fn",
            "_",
            "__reserved",
            "9starts_with_digit",
        ] {
            let mut abi = fixture();
            abi.shader.entry_points[0].emitted_symbol = name.to_string();
            assert!(encode_wgpu_backend_abi(&abi).is_err(), "accepted {name:?}");
        }
    }
}
