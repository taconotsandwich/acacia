use std::collections::BTreeSet;

use super::{Shader, ShaderCodecError};
#[cfg(any(feature = "authoring", test))]
use crate::byte_codec::Writer;
use crate::byte_codec::{CodecError, Reader};
use crate::{SHADER_ASSET_VERSION, VariantKey};

impl CodecError for ShaderCodecError {
    fn from_codec_message(reason: String) -> Self {
        Self::new(reason)
    }
}
#[cfg(feature = "compute")]
use acacia_gpu::{
    ComputeKernelDescriptor, ComputeShaderMetadata, ComputeStorageBufferLayout, ComputeStorageTextureLayout,
    ComputeTextureLayout, ComputeUniformField, ComputeUniformLayout, engine::texture_format_from_u8,
};
#[cfg(feature = "compute")]
use acacia_rhi::TextureSampleClass;

const MAGIC: &[u8; 4] = b"ACSA";

#[cfg(any(feature = "authoring", test))]
pub(crate) fn encode(asset: &Shader) -> Result<Vec<u8>, ShaderCodecError> {
    let mut writer = Writer::<ShaderCodecError>::default();
    writer.bytes(MAGIC);
    writer.u32(SHADER_ASSET_VERSION);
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
    Ok(writer.into_vec())
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Shader, ShaderCodecError> {
    let mut reader = Reader::new(bytes);
    if reader.array::<4>("magic")? != *MAGIC {
        return Err(ShaderCodecError::new("magic is not ACSA"));
    }
    let version = reader.u32("version")?;
    if version != SHADER_ASSET_VERSION {
        return Err(ShaderCodecError::new(format!(
            "shader asset: unsupported version {version}; expected {SHADER_ASSET_VERSION}"
        )));
    }

    let shader = reader.string("shader key")?;
    if shader.is_empty() {
        return Err(ShaderCodecError::new("shader key is empty"));
    }
    let mut defines = BTreeSet::new();
    for _ in 0..reader.count("define count", 4)? {
        if !defines.insert(reader.string("define")?) {
            return Err(ShaderCodecError::new("shader key contains a duplicate define"));
        }
    }
    let compute_tag = reader.u8("compute metadata tag")?;
    #[cfg(feature = "compute")]
    let compute = match compute_tag {
        0 => None,
        1 => Some(decode_compute(&mut reader)?),
        value => {
            return Err(ShaderCodecError::new(format!("invalid compute metadata tag {value}")));
        }
    };
    #[cfg(not(feature = "compute"))]
    match compute_tag {
        0 => {}
        1 => {
            return Err(ShaderCodecError::new(
                "compute metadata requires the compute capability",
            ));
        }
        value => {
            return Err(ShaderCodecError::new(format!("invalid compute metadata tag {value}")));
        }
    }
    if !reader.is_empty() {
        return Err(ShaderCodecError::new("trailing bytes after baked shader asset"));
    }
    let key = VariantKey::new(shader, defines);
    #[cfg(feature = "compute")]
    {
        Ok(match compute {
            Some(metadata) => crate::engine::new_shader_with_compute(key, metadata),
            None => crate::engine::new_shader(key),
        })
    }
    #[cfg(not(feature = "compute"))]
    {
        Ok(crate::engine::new_shader(key))
    }
}

#[cfg(all(feature = "compute", any(feature = "authoring", test)))]
fn encode_compute(
    writer: &mut Writer<ShaderCodecError>,
    metadata: &ComputeShaderMetadata,
) -> Result<(), ShaderCodecError> {
    writer.count(metadata.kernels().len(), "kernel count")?;
    for kernel in metadata.kernels() {
        writer.string(&kernel.name, "kernel name")?;
        for dimension in kernel.workgroup_size {
            writer.u32(dimension);
        }
        writer.count(kernel.bindings.len(), "kernel binding count")?;
        for binding in &kernel.bindings {
            writer.u32(*binding);
        }
    }

    writer.count(metadata.uniforms().len(), "uniform field count")?;
    for uniform in metadata.uniforms() {
        writer.string(&uniform.name, "uniform field name")?;
        writer.usize(uniform.offset, "uniform field offset")?;
        writer.usize(uniform.size, "uniform field size")?;
    }

    writer.count(metadata.storage_buffers().len(), "storage buffer count")?;
    for buffer in metadata.storage_buffers() {
        writer.string(&buffer.name, "storage buffer name")?;
        writer.u32(buffer.binding);
        writer.u8(u8::from(buffer.read_only));
    }

    writer.count(metadata.uniform_buffers().len(), "uniform buffer count")?;
    for buffer in metadata.uniform_buffers() {
        writer.string(&buffer.name, "uniform buffer name")?;
        writer.u32(buffer.binding);
    }

    writer.count(metadata.textures().len(), "texture count")?;
    for texture in metadata.textures() {
        writer.string(&texture.name, "texture name")?;
        writer.u32(texture.binding);
        let sample_tag = match texture.sample_type {
            TextureSampleClass::Float => 1,
            TextureSampleClass::Uint => 2,
            TextureSampleClass::Sint => 3,
            TextureSampleClass::Depth => {
                return Err(ShaderCodecError::new(
                    "compute textures do not support depth sample types",
                ));
            }
        };
        writer.u8(sample_tag);
    }

    writer.count(metadata.storage_textures().len(), "storage texture count")?;
    for texture in metadata.storage_textures() {
        writer.string(&texture.name, "storage texture name")?;
        writer.u32(texture.binding);
        writer.u8(texture.format as u8);
    }
    writer.usize(metadata.uniform_size(), "uniform data size")?;
    Ok(())
}

#[cfg(feature = "compute")]
fn decode_compute(reader: &mut Reader<'_, ShaderCodecError>) -> Result<ComputeShaderMetadata, ShaderCodecError> {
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
            1 => TextureSampleClass::Float,
            2 => TextureSampleClass::Uint,
            3 => TextureSampleClass::Sint,
            value => {
                return Err(ShaderCodecError::new(format!("invalid texture sample type {value}")));
            }
        };
        textures.push(ComputeTextureLayout {
            name,
            binding,
            sample_type,
        });
    }

    let mut storage_textures = Vec::new();
    for _ in 0..reader.count("storage texture count", 9)? {
        let name = reader.string("storage texture name")?;
        let binding = reader.u32("storage texture binding")?;
        let tag = reader.u8("storage texture format")?;
        let format = texture_format_from_u8(tag)
            .ok_or_else(|| ShaderCodecError::new(format!("invalid storage texture format {tag}")))?;
        storage_textures.push(ComputeStorageTextureLayout { name, binding, format });
    }

    ComputeShaderMetadata::new(
        kernels,
        uniforms,
        storage_buffers,
        uniform_buffers,
        textures,
        storage_textures,
        reader.usize("uniform data size")?,
    )
    .map_err(|error| ShaderCodecError::new(error.to_string()))
}
