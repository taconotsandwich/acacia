use std::collections::BTreeSet;

#[cfg(feature = "compute")]
use acacia_gpu::{
    ComputeKernelDescriptor, ComputeStorageBufferLayout, ComputeTextureLayout,
    ComputeTextureSampleType, ComputeUniformField, ComputeUniformLayout,
};

#[cfg(feature = "compute")]
use super::ComputeShaderMetadata;
use super::{ShaderAsset, ShaderAssetCodecError};
use crate::VariantKey;

const MAGIC: &[u8; 4] = b"ACSA";
const MAJOR: u16 = 1;
const MINOR: u16 = 0;

#[cfg(any(feature = "authoring", test))]
pub(super) fn encode(asset: &ShaderAsset) -> Result<Vec<u8>, ShaderAssetCodecError> {
    let mut writer = Writer::default();
    writer.bytes(MAGIC);
    writer.u16(MAJOR);
    writer.u16(MINOR);
    writer.string(&asset.key.shader, "shader key")?;
    writer.count(asset.key.defines.len(), "define count")?;
    for define in &asset.key.defines {
        writer.string(define, "define")?;
    }

    #[cfg(feature = "compute")]
    {
        match &asset.compute {
            None => writer.u8(0),
            Some(metadata) => {
                writer.u8(1);
                encode_compute(&mut writer, metadata)?;
            }
        }
    }
    #[cfg(not(feature = "compute"))]
    writer.u8(0);
    Ok(writer.output)
}

pub(super) fn decode(bytes: &[u8]) -> Result<ShaderAsset, ShaderAssetCodecError> {
    let mut reader = Reader::new(bytes);
    if reader.array::<4>("magic")? != *MAGIC {
        return Err(ShaderAssetCodecError::new("magic is not ACSA"));
    }
    let major = reader.u16("major version")?;
    let minor = reader.u16("minor version")?;
    if major != MAJOR || minor != MINOR {
        return Err(ShaderAssetCodecError::new(format!(
            "unsupported format version {major}.{minor}"
        )));
    }

    let shader = reader.string("shader key")?;
    if shader.is_empty() {
        return Err(ShaderAssetCodecError::new("shader key is empty"));
    }
    let mut defines = BTreeSet::new();
    for _ in 0..reader.count("define count", 4)? {
        if !defines.insert(reader.string("define")?) {
            return Err(ShaderAssetCodecError::new(
                "shader key contains a duplicate define",
            ));
        }
    }
    let compute_tag = reader.u8("compute metadata tag")?;
    #[cfg(feature = "compute")]
    let compute = match compute_tag {
        0 => None,
        1 => Some(decode_compute(&mut reader)?),
        value => {
            return Err(ShaderAssetCodecError::new(format!(
                "invalid compute metadata tag {value}"
            )));
        }
    };
    #[cfg(not(feature = "compute"))]
    match compute_tag {
        0 => {}
        1 => {
            return Err(ShaderAssetCodecError::new(
                "compute metadata requires the compute capability",
            ));
        }
        value => {
            return Err(ShaderAssetCodecError::new(format!(
                "invalid compute metadata tag {value}"
            )));
        }
    }
    if !reader.is_empty() {
        return Err(ShaderAssetCodecError::new(
            "trailing bytes after baked shader asset",
        ));
    }
    let key = VariantKey::new(shader, defines);
    #[cfg(feature = "compute")]
    {
        Ok(match compute {
            Some(metadata) => ShaderAsset::with_compute(key, metadata),
            None => ShaderAsset::new(key),
        })
    }
    #[cfg(not(feature = "compute"))]
    {
        Ok(ShaderAsset::new(key))
    }
}

#[cfg(all(feature = "compute", any(feature = "authoring", test)))]
fn encode_compute(
    writer: &mut Writer,
    metadata: &ComputeShaderMetadata,
) -> Result<(), ShaderAssetCodecError> {
    writer.count(metadata.kernels.len(), "kernel count")?;
    for kernel in &metadata.kernels {
        writer.string(&kernel.name, "kernel name")?;
        for dimension in kernel.workgroup_size {
            writer.u32(dimension);
        }
        writer.count(kernel.bindings.len(), "kernel binding count")?;
        for binding in &kernel.bindings {
            writer.u32(*binding);
        }
    }

    writer.count(metadata.uniforms.len(), "uniform field count")?;
    for uniform in &metadata.uniforms {
        writer.string(&uniform.name, "uniform field name")?;
        writer.usize(uniform.offset, "uniform field offset")?;
        writer.usize(uniform.size, "uniform field size")?;
    }

    writer.count(metadata.storage_buffers.len(), "storage buffer count")?;
    for buffer in &metadata.storage_buffers {
        writer.string(&buffer.name, "storage buffer name")?;
        writer.u32(buffer.binding);
        writer.u8(u8::from(buffer.read_only));
    }

    writer.count(metadata.uniform_buffers.len(), "uniform buffer count")?;
    for buffer in &metadata.uniform_buffers {
        writer.string(&buffer.name, "uniform buffer name")?;
        writer.u32(buffer.binding);
    }

    writer.count(metadata.textures.len(), "texture count")?;
    for texture in &metadata.textures {
        writer.string(&texture.name, "texture name")?;
        writer.u32(texture.binding);
        writer.u8(match texture.sample_type {
            ComputeTextureSampleType::Float => 1,
            ComputeTextureSampleType::Uint => 2,
            ComputeTextureSampleType::Sint => 3,
        });
    }
    writer.usize(metadata.uniform_size, "uniform data size")?;
    Ok(())
}

#[cfg(feature = "compute")]
fn decode_compute(reader: &mut Reader<'_>) -> Result<ComputeShaderMetadata, ShaderAssetCodecError> {
    let mut kernels = Vec::new();
    for _ in 0..reader.count("kernel count", 20)? {
        let name = reader.string("kernel name")?;
        let workgroup_size = [
            reader.u32("workgroup x")?,
            reader.u32("workgroup y")?,
            reader.u32("workgroup z")?,
        ];
        let mut bindings = Vec::new();
        for _ in 0..reader.count("kernel binding count", 4)? {
            bindings.push(reader.u32("kernel binding")?);
        }
        kernels.push(ComputeKernelDescriptor {
            name,
            workgroup_size,
            bindings,
        });
    }

    let mut uniforms = Vec::new();
    for _ in 0..reader.count("uniform field count", 20)? {
        uniforms.push(ComputeUniformField {
            name: reader.string("uniform field name")?,
            offset: reader.usize("uniform field offset")?,
            size: reader.usize("uniform field size")?,
        });
    }

    let mut storage_buffers = Vec::new();
    for _ in 0..reader.count("storage buffer count", 9)? {
        storage_buffers.push(ComputeStorageBufferLayout {
            name: reader.string("storage buffer name")?,
            binding: reader.u32("storage buffer binding")?,
            read_only: reader.boolean("storage buffer access")?,
        });
    }

    let mut uniform_buffers = Vec::new();
    for _ in 0..reader.count("uniform buffer count", 8)? {
        uniform_buffers.push(ComputeUniformLayout {
            name: reader.string("uniform buffer name")?,
            binding: reader.u32("uniform buffer binding")?,
        });
    }

    let mut textures = Vec::new();
    for _ in 0..reader.count("texture count", 9)? {
        let name = reader.string("texture name")?;
        let binding = reader.u32("texture binding")?;
        let sample_type = match reader.u8("texture sample type")? {
            1 => ComputeTextureSampleType::Float,
            2 => ComputeTextureSampleType::Uint,
            3 => ComputeTextureSampleType::Sint,
            value => {
                return Err(ShaderAssetCodecError::new(format!(
                    "invalid texture sample type {value}"
                )));
            }
        };
        textures.push(ComputeTextureLayout {
            name,
            binding,
            sample_type,
        });
    }

    ComputeShaderMetadata::new(
        kernels,
        uniforms,
        storage_buffers,
        uniform_buffers,
        textures,
        reader.usize("uniform data size")?,
    )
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

    #[cfg(feature = "compute")]
    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    #[cfg(feature = "compute")]
    fn usize(&mut self, value: usize, field: &str) -> Result<(), ShaderAssetCodecError> {
        self.u64(
            u64::try_from(value)
                .map_err(|_| ShaderAssetCodecError::new(format!("{field} exceeds u64")))?,
        );
        Ok(())
    }

    fn count(&mut self, value: usize, field: &str) -> Result<(), ShaderAssetCodecError> {
        self.u32(
            u32::try_from(value)
                .map_err(|_| ShaderAssetCodecError::new(format!("{field} exceeds u32")))?,
        );
        Ok(())
    }

    fn string(&mut self, value: &str, field: &str) -> Result<(), ShaderAssetCodecError> {
        self.count(value.len(), field)?;
        self.bytes(value.as_bytes());
        Ok(())
    }
}

struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    fn take(&mut self, length: usize, field: &str) -> Result<&'a [u8], ShaderAssetCodecError> {
        if length > self.remaining.len() {
            return Err(ShaderAssetCodecError::new(format!("truncated {field}")));
        }
        let (value, remaining) = self.remaining.split_at(length);
        self.remaining = remaining;
        Ok(value)
    }

    fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], ShaderAssetCodecError> {
        self.take(N, field)?
            .try_into()
            .map_err(|_| ShaderAssetCodecError::new(format!("truncated {field}")))
    }

    fn u8(&mut self, field: &str) -> Result<u8, ShaderAssetCodecError> {
        Ok(self.array::<1>(field)?[0])
    }

    fn u16(&mut self, field: &str) -> Result<u16, ShaderAssetCodecError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }

    fn u32(&mut self, field: &str) -> Result<u32, ShaderAssetCodecError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }

    #[cfg(feature = "compute")]
    fn u64(&mut self, field: &str) -> Result<u64, ShaderAssetCodecError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }

    #[cfg(feature = "compute")]
    fn usize(&mut self, field: &str) -> Result<usize, ShaderAssetCodecError> {
        usize::try_from(self.u64(field)?)
            .map_err(|_| ShaderAssetCodecError::new(format!("{field} exceeds usize")))
    }

    fn count(&mut self, field: &str, minimum_size: usize) -> Result<usize, ShaderAssetCodecError> {
        let count = self.u32(field)? as usize;
        if minimum_size > 0 && count > self.remaining.len() / minimum_size {
            return Err(ShaderAssetCodecError::new(format!(
                "{field} exceeds remaining input"
            )));
        }
        Ok(count)
    }

    fn string(&mut self, field: &str) -> Result<String, ShaderAssetCodecError> {
        let length = self.u32(field)? as usize;
        std::str::from_utf8(self.take(length, field)?)
            .map(str::to_owned)
            .map_err(|_| ShaderAssetCodecError::new(format!("{field} is not UTF-8")))
    }

    #[cfg(feature = "compute")]
    fn boolean(&mut self, field: &str) -> Result<bool, ShaderAssetCodecError> {
        match self.u8(field)? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(ShaderAssetCodecError::new(format!(
                "{field} has invalid boolean value {value}"
            ))),
        }
    }

    fn is_empty(&self) -> bool {
        self.remaining.is_empty()
    }
}
