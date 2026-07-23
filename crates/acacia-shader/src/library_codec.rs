use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use acacia_gpu::{ShaderArtifactPackage, ShaderEntryPoint, ShaderOverride};
use acacia_rhi::{
    ArtifactFormatId, BackendId, PipelineConstantType, ShaderArtifact, ShaderDescriptor,
    ShaderEntryPointId, ShaderStage,
};

use crate::{ShaderLibrary, VariantKey};

const MAGIC: &[u8; 4] = b"ACSL";
const MAJOR: u16 = 1;
const MINOR: u16 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderLibraryCodecError {
    reason: String,
}

impl ShaderLibraryCodecError {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ShaderLibraryCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid baked shader library: {}", self.reason)
    }
}

impl std::error::Error for ShaderLibraryCodecError {}

impl ShaderLibrary {
    #[cfg(any(feature = "authoring", test))]
    pub fn encode(&self) -> Result<Vec<u8>, ShaderLibraryCodecError> {
        let mut blobs = BlobTable::default();
        for (_, package) in self.iter() {
            for descriptor in package.artifacts() {
                blobs.intern(Arc::clone(&descriptor.artifact.payload))?;
                blobs.intern(Arc::clone(&descriptor.artifact.backend_abi))?;
            }
        }

        let mut writer = Writer::default();
        writer.bytes(MAGIC);
        writer.u16(MAJOR);
        writer.u16(MINOR);
        writer.count(blobs.values.len(), "blob count")?;
        writer.count(self.len(), "variant count")?;
        for blob in &blobs.values {
            writer.sized_bytes(blob, "shader blob")?;
        }
        for (key, package) in self.iter() {
            encode_variant(&mut writer, &blobs, key, package)?;
        }
        Ok(writer.output)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ShaderLibraryCodecError> {
        let mut reader = Reader::new(bytes);
        if reader.array::<4>("magic")? != *MAGIC {
            return Err(ShaderLibraryCodecError::new("magic is not ACSL"));
        }
        let major = reader.u16("major version")?;
        let minor = reader.u16("minor version")?;
        if major != MAJOR || minor != MINOR {
            return Err(ShaderLibraryCodecError::new(format!(
                "unsupported format version {major}.{minor}"
            )));
        }
        let blob_count = reader.count("blob count", 8)?;
        let variant_count = reader.count("variant count", 4)?;
        let mut blobs = Vec::with_capacity(blob_count.min(4096));
        for _ in 0..blob_count {
            blobs.push(Arc::<[u8]>::from(reader.sized_bytes("shader blob")?));
        }

        let mut library = ShaderLibrary::new();
        for _ in 0..variant_count {
            let (key, package) = decode_variant(&mut reader, &blobs)?;
            library
                .insert(key, package)
                .map_err(|error| ShaderLibraryCodecError::new(error.to_string()))?;
        }
        if !reader.is_empty() {
            return Err(ShaderLibraryCodecError::new(
                "trailing bytes after the final shader variant",
            ));
        }
        Ok(library)
    }
}

#[cfg(any(feature = "authoring", test))]
fn encode_variant(
    writer: &mut Writer,
    blobs: &BlobTable,
    key: &VariantKey,
    package: &ShaderArtifactPackage,
) -> Result<(), ShaderLibraryCodecError> {
    writer.string(&key.shader, "shader name")?;
    writer.count(key.defines.len(), "define count")?;
    for define in &key.defines {
        writer.string(define, "define")?;
    }

    let mut artifacts: Vec<_> = package.artifacts().iter().collect();
    artifacts.sort_by_key(|descriptor| descriptor.artifact.backend.get());
    writer.count(artifacts.len(), "artifact count")?;
    for descriptor in artifacts {
        writer.optional_string(descriptor.label.as_deref(), "artifact label")?;
        writer.u64(descriptor.artifact.backend.get());
        writer.u64(descriptor.artifact.format.get());
        writer.bytes(&descriptor.package_digest);
        writer.bytes(&descriptor.artifact_digest);
        writer.bytes(&descriptor.interface_digest);
        writer.u32(blobs.index(&descriptor.artifact.payload)?);
        writer.u32(blobs.index(&descriptor.artifact.backend_abi)?);
    }

    let mut entries: Vec<_> = package.entries().iter().collect();
    entries.sort_by_key(|entry| entry.id);
    writer.count(entries.len(), "entry point count")?;
    for entry in entries {
        writer.u8(stage_tag(entry.stage));
        writer.bytes(&[0; 3]);
        writer.u64(entry.id.namespace());
        writer.u64(entry.id.local());
        writer.string(&entry.name, "entry point name")?;
    }

    let mut overrides: Vec<_> = package.overrides().iter().collect();
    overrides.sort_by_key(|value| value.id);
    writer.count(overrides.len(), "override count")?;
    for value in overrides {
        writer.u32(value.id);
        writer.u8(constant_type_tag(value.ty));
        writer.bytes(&[0; 3]);
        writer.string(&value.name, "override name")?;
    }
    Ok(())
}

fn decode_variant(
    reader: &mut Reader<'_>,
    blobs: &[Arc<[u8]>],
) -> Result<(VariantKey, ShaderArtifactPackage), ShaderLibraryCodecError> {
    let shader = reader.string("shader name")?;
    let define_count = reader.count("define count", 4)?;
    let mut defines = BTreeSet::new();
    for _ in 0..define_count {
        let define = reader.string("define")?;
        if !defines.insert(define) {
            return Err(ShaderLibraryCodecError::new(
                "variant contains a duplicate define",
            ));
        }
    }

    let artifact_count = reader.count("artifact count", 121)?;
    let mut artifacts = Vec::with_capacity(artifact_count.min(16));
    for _ in 0..artifact_count {
        let label = reader.optional_string("artifact label")?;
        let backend = BackendId::new(reader.u64("backend ID")?)
            .ok_or_else(|| ShaderLibraryCodecError::new("backend ID is zero"))?;
        let format = ArtifactFormatId::new(reader.u64("artifact format ID")?)
            .ok_or_else(|| ShaderLibraryCodecError::new("artifact format ID is zero"))?;
        let package_digest = reader.array::<32>("package digest")?;
        let artifact_digest = reader.array::<32>("artifact digest")?;
        let interface_digest = reader.array::<32>("interface digest")?;
        let payload = blob(blobs, reader.u32("payload blob index")?)?;
        let backend_abi = blob(blobs, reader.u32("ABI blob index")?)?;
        artifacts.push(ShaderDescriptor {
            label,
            package_digest,
            artifact_digest,
            interface_digest,
            artifact: ShaderArtifact {
                backend,
                format,
                payload,
                backend_abi,
            },
        });
    }

    let entry_count = reader.count("entry point count", 24)?;
    let mut entries = Vec::with_capacity(entry_count.min(64));
    for _ in 0..entry_count {
        let stage = decode_stage(reader.u8("entry point stage")?)?;
        reader.zero(3, "entry point reserved field")?;
        let id = ShaderEntryPointId::new(
            reader.u64("entry point namespace")?,
            reader.u64("entry point local ID")?,
        )
        .ok_or_else(|| ShaderLibraryCodecError::new("entry point ID is zero"))?;
        entries.push(ShaderEntryPoint {
            stage,
            name: reader.string("entry point name")?,
            id,
        });
    }

    let override_count = reader.count("override count", 12)?;
    let mut overrides = Vec::with_capacity(override_count.min(64));
    for _ in 0..override_count {
        let id = reader.u32("override ID")?;
        let ty = decode_constant_type(reader.u8("override type")?)?;
        reader.zero(3, "override reserved field")?;
        overrides.push(ShaderOverride {
            name: reader.string("override name")?,
            id,
            ty,
        });
    }

    let package = ShaderArtifactPackage::new(artifacts, entries, overrides)
        .map_err(ShaderLibraryCodecError::new)?;
    Ok((VariantKey::new(shader, defines), package))
}

fn blob(blobs: &[Arc<[u8]>], index: u32) -> Result<Arc<[u8]>, ShaderLibraryCodecError> {
    blobs
        .get(index as usize)
        .cloned()
        .ok_or_else(|| ShaderLibraryCodecError::new("blob index is out of range"))
}

#[cfg(any(feature = "authoring", test))]
#[derive(Default)]
struct BlobTable {
    values: Vec<Arc<[u8]>>,
}

#[cfg(any(feature = "authoring", test))]
impl BlobTable {
    fn intern(&mut self, value: Arc<[u8]>) -> Result<u32, ShaderLibraryCodecError> {
        if let Some(index) = self.values.iter().position(|existing| **existing == *value) {
            return u32::try_from(index)
                .map_err(|_| ShaderLibraryCodecError::new("blob table exceeds u32"));
        }
        let index = u32::try_from(self.values.len())
            .map_err(|_| ShaderLibraryCodecError::new("blob table exceeds u32"))?;
        self.values.push(value);
        Ok(index)
    }

    fn index(&self, value: &[u8]) -> Result<u32, ShaderLibraryCodecError> {
        self.values
            .iter()
            .position(|existing| existing.as_ref() == value)
            .and_then(|index| u32::try_from(index).ok())
            .ok_or_else(|| ShaderLibraryCodecError::new("artifact references an unknown blob"))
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

    fn count(&mut self, value: usize, field: &str) -> Result<(), ShaderLibraryCodecError> {
        self.u32(u32::try_from(value).map_err(|_| {
            ShaderLibraryCodecError::new(format!("{field} exceeds the format limit"))
        })?);
        Ok(())
    }

    fn sized_bytes(&mut self, value: &[u8], field: &str) -> Result<(), ShaderLibraryCodecError> {
        self.u64(u64::try_from(value.len()).map_err(|_| {
            ShaderLibraryCodecError::new(format!("{field} exceeds the format limit"))
        })?);
        self.bytes(value);
        Ok(())
    }

    fn string(&mut self, value: &str, field: &str) -> Result<(), ShaderLibraryCodecError> {
        self.count(value.len(), field)?;
        self.bytes(value.as_bytes());
        Ok(())
    }

    fn optional_string(
        &mut self,
        value: Option<&str>,
        field: &str,
    ) -> Result<(), ShaderLibraryCodecError> {
        match value {
            Some(value) => {
                self.u8(1);
                self.string(value, field)
            }
            None => {
                self.u8(0);
                Ok(())
            }
        }
    }
}

struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    fn take(&mut self, length: usize, field: &str) -> Result<&'a [u8], ShaderLibraryCodecError> {
        if length > self.remaining.len() {
            return Err(ShaderLibraryCodecError::new(format!("truncated {field}")));
        }
        let (value, remaining) = self.remaining.split_at(length);
        self.remaining = remaining;
        Ok(value)
    }

    fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], ShaderLibraryCodecError> {
        self.take(N, field)?
            .try_into()
            .map_err(|_| ShaderLibraryCodecError::new(format!("truncated {field}")))
    }

    fn u8(&mut self, field: &str) -> Result<u8, ShaderLibraryCodecError> {
        Ok(self.array::<1>(field)?[0])
    }

    fn u16(&mut self, field: &str) -> Result<u16, ShaderLibraryCodecError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }

    fn u32(&mut self, field: &str) -> Result<u32, ShaderLibraryCodecError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }

    fn u64(&mut self, field: &str) -> Result<u64, ShaderLibraryCodecError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }

    fn count(
        &mut self,
        field: &str,
        minimum_size: usize,
    ) -> Result<usize, ShaderLibraryCodecError> {
        let count = self.u32(field)? as usize;
        if minimum_size > 0 && count > self.remaining.len() / minimum_size {
            return Err(ShaderLibraryCodecError::new(format!(
                "{field} exceeds remaining input"
            )));
        }
        Ok(count)
    }

    fn sized_bytes(&mut self, field: &str) -> Result<&'a [u8], ShaderLibraryCodecError> {
        let length = usize::try_from(self.u64(field)?)
            .map_err(|_| ShaderLibraryCodecError::new(format!("{field} is too large")))?;
        self.take(length, field)
    }

    fn string(&mut self, field: &str) -> Result<String, ShaderLibraryCodecError> {
        let length = self.u32(field)? as usize;
        let bytes = self.take(length, field)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| ShaderLibraryCodecError::new(format!("{field} is not UTF-8")))
    }

    fn optional_string(&mut self, field: &str) -> Result<Option<String>, ShaderLibraryCodecError> {
        match self.u8(field)? {
            0 => Ok(None),
            1 => self.string(field).map(Some),
            value => Err(ShaderLibraryCodecError::new(format!(
                "{field} has invalid presence tag {value}"
            ))),
        }
    }

    fn zero(&mut self, length: usize, field: &str) -> Result<(), ShaderLibraryCodecError> {
        if self.take(length, field)?.iter().any(|byte| *byte != 0) {
            return Err(ShaderLibraryCodecError::new(format!("{field} is not zero")));
        }
        Ok(())
    }

    fn is_empty(&self) -> bool {
        self.remaining.is_empty()
    }
}

#[cfg(any(feature = "authoring", test))]
const fn stage_tag(stage: ShaderStage) -> u8 {
    match stage {
        ShaderStage::Vertex => 1,
        ShaderStage::Fragment => 2,
        ShaderStage::Compute => 3,
    }
}

fn decode_stage(value: u8) -> Result<ShaderStage, ShaderLibraryCodecError> {
    match value {
        1 => Ok(ShaderStage::Vertex),
        2 => Ok(ShaderStage::Fragment),
        3 => Ok(ShaderStage::Compute),
        _ => Err(ShaderLibraryCodecError::new(format!(
            "unknown shader stage {value}"
        ))),
    }
}

#[cfg(any(feature = "authoring", test))]
const fn constant_type_tag(value: PipelineConstantType) -> u8 {
    match value {
        PipelineConstantType::Bool => 1,
        PipelineConstantType::I32 => 2,
        PipelineConstantType::U32 => 3,
        PipelineConstantType::F16 => 4,
        PipelineConstantType::F32 => 5,
    }
}

fn decode_constant_type(value: u8) -> Result<PipelineConstantType, ShaderLibraryCodecError> {
    match value {
        1 => Ok(PipelineConstantType::Bool),
        2 => Ok(PipelineConstantType::I32),
        3 => Ok(PipelineConstantType::U32),
        4 => Ok(PipelineConstantType::F16),
        5 => Ok(PipelineConstantType::F32),
        _ => Err(ShaderLibraryCodecError::new(format!(
            "unknown pipeline constant type {value}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(payload: Arc<[u8]>) -> ShaderArtifactPackage {
        let interface_digest = [3; 32];
        ShaderArtifactPackage::new(
            vec![ShaderDescriptor {
                label: Some("fixture".to_string()),
                package_digest: [1; 32],
                artifact_digest: [2; 32],
                interface_digest,
                artifact: ShaderArtifact {
                    backend: BackendId::WGPU,
                    format: ArtifactFormatId::WGPU_WGSL,
                    payload,
                    backend_abi: Arc::from([4, 5]),
                },
            }],
            vec![ShaderEntryPoint {
                stage: ShaderStage::Vertex,
                name: "vs_main".to_string(),
                id: ShaderEntryPointId::new(7, 1).unwrap(),
            }],
            Vec::new(),
        )
        .unwrap()
    }

    #[test]
    fn round_trip_is_deterministic_and_shares_blobs() {
        let shared: Arc<[u8]> = Arc::from(*b"shader");
        let library = ShaderLibrary::from_packages([
            (
                VariantKey::new("b", BTreeSet::new()),
                package(Arc::clone(&shared)),
            ),
            (VariantKey::new("a", BTreeSet::new()), package(shared)),
        ])
        .unwrap();

        let encoded = library.encode().unwrap();
        assert_eq!(encoded, library.encode().unwrap());
        let decoded = ShaderLibrary::decode(&encoded).unwrap();
        assert_eq!(decoded.len(), 2);
        let a = decoded
            .package(&VariantKey::new("a", BTreeSet::new()))
            .unwrap();
        let b = decoded
            .package(&VariantKey::new("b", BTreeSet::new()))
            .unwrap();
        assert!(Arc::ptr_eq(
            &a.artifacts()[0].artifact.payload,
            &b.artifacts()[0].artifact.payload
        ));
    }

    #[test]
    fn rejects_truncation_and_trailing_bytes() {
        let library = ShaderLibrary::from_packages([(
            VariantKey::new("one", BTreeSet::new()),
            package(Arc::from(*b"shader")),
        )])
        .unwrap();
        let encoded = library.encode().unwrap();
        for length in 0..encoded.len() {
            assert!(ShaderLibrary::decode(&encoded[..length]).is_err());
        }
        let mut trailing = encoded;
        trailing.push(0);
        assert!(ShaderLibrary::decode(&trailing).is_err());
    }
}
