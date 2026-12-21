use std::collections::HashSet;
use std::fmt;

use acacia_core::{AssetId, AssetRef, TextureColorSpace};
use acacia_render::material::{
    MATERIAL_INSTANCE_SCHEMA, MaterialInstance, MaterialInstanceDescriptor, MaterialInstanceTexture, MaterialProperty,
    MaterialShader,
};
use acacia_value::Value;
use sha2::{Digest, Sha256};

/// Why compiling a [`MaterialInstanceDescriptor`] against its compiled shader failed.
#[derive(Debug)]
pub enum MaterialInstanceCompileError {
    UnsupportedSchema { actual: u32, expected: u32 },
    NilShader,
    ShaderMismatch { referenced: AssetId, received: AssetId },
    UnalignedUniformSize { size: u32 },
    UnknownProperty { name: String },
    InvalidPropertyValue { property: String, detail: String },
    PropertyRequiresAsset { property: String },
    PackUniform { property: String, detail: String },
    UnalignedUniformOffset { offset: u32 },
    UniformWriteOutOfBounds { offset: u32, buffer_size: usize },
}

impl fmt::Display for MaterialInstanceCompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchema { actual, expected } => {
                write!(
                    f,
                    "material instance: unsupported version {actual}; expected {expected}"
                )
            }
            Self::NilShader => f.write_str("material instance references a nil material shader"),
            Self::ShaderMismatch { referenced, received } => write!(
                f,
                "material instance references shader {referenced}, but validation received {received}"
            ),
            Self::UnalignedUniformSize { size } => {
                write!(f, "material shader uniform size {size} is not word aligned")
            }
            Self::UnknownProperty { name } => write!(f, "material instance overrides unknown property '{name}'"),
            Self::InvalidPropertyValue { property, detail } => write!(f, "material property '{property}': {detail}"),
            Self::PropertyRequiresAsset { property } => {
                write!(f, "material property '{property}' requires an asset value")
            }
            Self::PackUniform { property, detail } => write!(f, "material property '{property}': {detail}"),
            Self::UnalignedUniformOffset { offset } => {
                write!(f, "material uniform offset {offset} is not word aligned")
            }
            Self::UniformWriteOutOfBounds { offset, buffer_size } => write!(
                f,
                "material uniform write at byte {offset} exceeds its {buffer_size}-byte buffer"
            ),
        }
    }
}

impl std::error::Error for MaterialInstanceCompileError {}

pub(super) fn compile(
    descriptor: &MaterialInstanceDescriptor,
    shader_id: AssetId,
    shader: &MaterialShader,
) -> Result<MaterialInstance, MaterialInstanceCompileError> {
    if descriptor.schema != MATERIAL_INSTANCE_SCHEMA {
        return Err(MaterialInstanceCompileError::UnsupportedSchema {
            actual: descriptor.schema,
            expected: MATERIAL_INSTANCE_SCHEMA,
        });
    }
    if descriptor.shader.is_nil() {
        return Err(MaterialInstanceCompileError::NilShader);
    }
    if descriptor.shader.id() != shader_id {
        return Err(MaterialInstanceCompileError::ShaderMismatch {
            referenced: descriptor.shader.id(),
            received: shader_id,
        });
    }
    if !shader.uniform_size.is_multiple_of(4) {
        return Err(MaterialInstanceCompileError::UnalignedUniformSize {
            size: shader.uniform_size,
        });
    }

    let declared = shader
        .properties
        .iter()
        .map(MaterialProperty::name)
        .collect::<HashSet<_>>();
    if let Some(unknown) = descriptor
        .properties
        .keys()
        .find(|name| !declared.contains(name.as_str()))
    {
        return Err(MaterialInstanceCompileError::UnknownProperty { name: unknown.clone() });
    }

    let mut uniform_words = vec![0; shader.uniform_size as usize / 4];
    let mut textures = Vec::new();
    for property in &shader.properties {
        let override_value = descriptor.properties.get(property.name());
        compile_property(property, override_value, &mut uniform_words, &mut textures)?;
    }
    let value_digest = value_digest(shader, &uniform_words, &textures);

    Ok(MaterialInstance {
        shader: descriptor.shader,
        shader_descriptor_digest: shader.descriptor_digest,
        value_digest,
        uniform_words,
        textures,
    })
}

fn compile_property(
    property: &MaterialProperty,
    override_value: Option<&Value>,
    words: &mut [u32],
    textures: &mut Vec<MaterialInstanceTexture>,
) -> Result<(), MaterialInstanceCompileError> {
    let value = match override_value {
        Some(value) => {
            property
                .kind
                .validate_value(value)
                .map_err(|err| MaterialInstanceCompileError::InvalidPropertyValue {
                    property: property.name.clone(),
                    detail: err.to_string(),
                })?;
            value
        }
        None => &property.default,
    };
    if let Some(binding) = property.texture {
        let Value::Asset(id) = value else {
            return Err(MaterialInstanceCompileError::PropertyRequiresAsset {
                property: property.name.clone(),
            });
        };
        textures.push(MaterialInstanceTexture {
            name: property.name.clone(),
            binding: binding.binding,
            sampler_binding: binding.sampler_binding,
            color_space: binding.color_space,
            texture: AssetRef::new(*id),
        });
        return Ok(());
    }
    let (packed, count) =
        property
            .kind
            .pack_uniform_words(value)
            .map_err(|err| MaterialInstanceCompileError::PackUniform {
                property: property.name.clone(),
                detail: err.to_string(),
            })?;
    write_words(words, property.offset, &packed[..count])
}

fn write_words(words: &mut [u32], offset: u32, values: &[u32]) -> Result<(), MaterialInstanceCompileError> {
    if !offset.is_multiple_of(4) {
        return Err(MaterialInstanceCompileError::UnalignedUniformOffset { offset });
    }
    let start = offset as usize / 4;
    let end = start + values.len();
    let Some(destination) = words.get_mut(start..end) else {
        return Err(MaterialInstanceCompileError::UniformWriteOutOfBounds {
            offset,
            buffer_size: words.len() * 4,
        });
    };
    destination.copy_from_slice(values);
    Ok(())
}

fn value_digest(shader: &MaterialShader, uniform_words: &[u32], textures: &[MaterialInstanceTexture]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    acacia_shader_aot::sha256_hash_field(&mut hasher, b"acacia-material-instance-values");
    acacia_shader_aot::sha256_hash_field(&mut hasher, &shader.descriptor_digest);
    for word in uniform_words {
        acacia_shader_aot::sha256_hash_field(&mut hasher, &word.to_le_bytes());
    }
    for texture in textures {
        acacia_shader_aot::sha256_hash_field(&mut hasher, texture.name.as_bytes());
        acacia_shader_aot::sha256_hash_field(&mut hasher, &texture.binding.to_le_bytes());
        acacia_shader_aot::sha256_hash_field(&mut hasher, &texture.sampler_binding.to_le_bytes());
        let color_space = match texture.color_space {
            TextureColorSpace::Srgb => 0,
            TextureColorSpace::Linear => 1,
        };
        acacia_shader_aot::sha256_hash_field(&mut hasher, &[color_space]);
        acacia_shader_aot::sha256_hash_field(
            &mut hasher,
            acacia_core::engine::asset_id_as_bytes(&texture.texture.id()),
        );
    }
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    digest
}

#[cfg(test)]
#[path = "tests/material_instance/mod.rs"]
mod tests;
