use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_gpu::{ShaderArtifactPackage, ShaderEntryPoint, ShaderOverride};
use acacia_rhi::{
    ArtifactFormatId, BackendId, PipelineConstantType, ShaderArtifact, ShaderDescriptor,
    ShaderEntryPointId, ShaderStage,
};

use crate::{ShaderLibrary, VariantKey};

mod stream;

use stream::Reader;
#[cfg(any(feature = "authoring", test))]
use stream::Writer;

const MAGIC: &[u8; 4] = b"ACSL";
const MAJOR: u16 = 1;
const MINOR: u16 = 1;
const STORED: u8 = 0;
const LZ4: u8 = 1;
/// An LZ4 block never yields more than 255 output bytes per input byte, so a
/// declared body length above this is a bad stream rather than a big library.
const MAX_LZ4_EXPANSION: usize = 255;

/// The bytes an empty library encodes to: `ACSL`, major 1, minor 1, `STORED`,
/// a body length of 8, a zero blob count and a zero variant count.
/// `crates/acacia-runtime/build.rs` hand-copies them for the fallback library
/// it bakes when `ACACIA_SHADER_LIBRARY_PATH` is unset, so they stay readable
/// without the `authoring` feature that gates the encoder.
pub const EMPTY_SHADER_LIBRARY: &[u8; 25] =
    b"ACSL\x01\x00\x01\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid baked shader library: {reason}")]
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

impl ShaderLibrary {
    #[cfg(any(feature = "authoring", test))]
    pub fn encode(&self) -> Result<Vec<u8>, ShaderLibraryCodecError> {
        let body = self.encode_body()?;
        let compressed = lz4_flex::block::compress(&body);
        let (compression, payload) = if compressed.len() < body.len() {
            (LZ4, compressed.as_slice())
        } else {
            (STORED, body.as_slice())
        };

        let mut writer = Writer::default();
        writer.bytes(MAGIC);
        writer.u16(MAJOR);
        writer.u16(MINOR);
        writer.u8(compression);
        writer.u64(body.len() as u64);
        writer.bytes(payload);
        Ok(writer.output)
    }

    #[cfg(any(feature = "authoring", test))]
    fn encode_body(&self) -> Result<Vec<u8>, ShaderLibraryCodecError> {
        let mut blobs = BlobTable::default();
        for (_, package) in self.iter() {
            for descriptor in package.artifacts() {
                blobs.intern(Arc::clone(&descriptor.artifact.payload))?;
                blobs.intern(Arc::clone(&descriptor.artifact.backend_abi))?;
            }
        }

        let mut writer = Writer::default();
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
        let compression = reader.u8("compression tag")?;
        let body_length = reader.u64("body length")?;
        let body = decompress_body(compression, body_length, reader.rest())?;
        Self::decode_body(&body)
    }

    fn decode_body(bytes: &[u8]) -> Result<Self, ShaderLibraryCodecError> {
        let mut reader = Reader::new(bytes);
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

fn decompress_body(
    compression: u8,
    declared_length: u64,
    payload: &[u8],
) -> Result<Cow<'_, [u8]>, ShaderLibraryCodecError> {
    let declared_length = usize::try_from(declared_length)
        .map_err(|_| ShaderLibraryCodecError::new("body length exceeds this platform"))?;
    match compression {
        STORED => {
            if payload.len() != declared_length {
                return Err(ShaderLibraryCodecError::new(format!(
                    "body length {declared_length} disagrees with the stored {} bytes",
                    payload.len()
                )));
            }
            Ok(Cow::Borrowed(payload))
        }
        LZ4 => {
            if declared_length > payload.len().saturating_mul(MAX_LZ4_EXPANSION) {
                return Err(ShaderLibraryCodecError::new(format!(
                    "body length {declared_length} cannot come from {} compressed bytes",
                    payload.len()
                )));
            }
            let body = lz4_flex::block::decompress(payload, declared_length)
                .map_err(|error| ShaderLibraryCodecError::new(format!("corrupt body: {error}")))?;
            if body.len() != declared_length {
                return Err(ShaderLibraryCodecError::new(format!(
                    "body length {declared_length} disagrees with the {} decompressed bytes",
                    body.len()
                )));
            }
            Ok(Cow::Owned(body))
        }
        _ => Err(ShaderLibraryCodecError::new(format!(
            "unknown compression tag {compression}"
        ))),
    }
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
    fn compresses_a_repetitive_library_and_round_trips_it() {
        let library = ShaderLibrary::from_packages((0..64).map(|index| {
            let payload: Arc<[u8]> = Arc::from(vec![index as u8; 512]);
            (
                VariantKey::new(format!("variant_{index}"), BTreeSet::new()),
                package(payload),
            )
        }))
        .unwrap();

        let encoded = library.encode().unwrap();
        let body_length = u64::from_le_bytes(encoded[9..17].try_into().unwrap());
        assert_eq!(encoded[8], LZ4, "a repetitive body must take the lz4 path");
        assert!(
            (encoded.len() as u64) < body_length,
            "container of {} bytes did not beat the {body_length} byte body",
            encoded.len()
        );
        assert_eq!(encoded, library.encode().unwrap());

        let decoded = ShaderLibrary::decode(&encoded).unwrap();
        assert_eq!(decoded.len(), 64);
        assert_eq!(
            decoded
                .package(&VariantKey::new("variant_7", BTreeSet::new()))
                .unwrap()
                .artifacts()[0]
                .artifact
                .payload
                .as_ref(),
            vec![7_u8; 512].as_slice()
        );
    }

    #[test]
    fn rejects_an_unknown_compression_tag() {
        let library = ShaderLibrary::from_packages([(
            VariantKey::new("one", BTreeSet::new()),
            package(Arc::from(*b"shader")),
        )])
        .unwrap();
        let mut encoded = library.encode().unwrap();
        encoded[8] = 9;
        let Err(error) = ShaderLibrary::decode(&encoded) else {
            panic!("the decoder accepted a container it must reject");
        };
        assert_eq!(
            error.to_string(),
            "invalid baked shader library: unknown compression tag 9"
        );
    }

    #[test]
    fn rejects_a_body_length_that_disagrees_with_the_payload() {
        let library = ShaderLibrary::from_packages([(
            VariantKey::new("one", BTreeSet::new()),
            package(Arc::from(*b"shader")),
        )])
        .unwrap();
        let mut encoded = library.encode().unwrap();
        let body_length = u64::from_le_bytes(encoded[9..17].try_into().unwrap());
        encoded[9..17].copy_from_slice(&(body_length + 1).to_le_bytes());
        let Err(error) = ShaderLibrary::decode(&encoded) else {
            panic!("the decoder accepted a container it must reject");
        };
        assert!(
            error.to_string().contains("disagrees"),
            "unexpected error: {error}"
        );

        encoded[9..17].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(ShaderLibrary::decode(&encoded).is_err());
    }

    #[test]
    fn rejects_a_minor_version_it_does_not_know() {
        let library = ShaderLibrary::from_packages([(
            VariantKey::new("one", BTreeSet::new()),
            package(Arc::from(*b"shader")),
        )])
        .unwrap();
        let mut encoded = library.encode().unwrap();
        encoded[6..8].copy_from_slice(&(MINOR - 1).to_le_bytes());
        let Err(error) = ShaderLibrary::decode(&encoded) else {
            panic!("the decoder accepted a container it must reject");
        };
        assert_eq!(
            error.to_string(),
            format!(
                "invalid baked shader library: unsupported format version {MAJOR}.{}",
                MINOR - 1
            )
        );

        encoded[6..8].copy_from_slice(&(MINOR + 1).to_le_bytes());
        assert!(ShaderLibrary::decode(&encoded).is_err());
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

    #[test]
    fn encodes_an_empty_library_to_the_fallback_constant() {
        assert_eq!(
            ShaderLibrary::new().encode().unwrap().as_slice(),
            EMPTY_SHADER_LIBRARY.as_slice(),
            "crates/acacia-runtime/build.rs writes these bytes by hand"
        );
        let decoded = ShaderLibrary::decode(EMPTY_SHADER_LIBRARY).unwrap();
        assert!(decoded.is_empty());
    }
}
