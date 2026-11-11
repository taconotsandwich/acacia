use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_material::{
    MATERIAL_INSTANCE_SCHEMA, MaterialInstance, MaterialInstanceDescriptor,
    MaterialInstanceTexture, MaterialProperty, MaterialPropertyValue, MaterialShader,
};
use sha2::{Digest, Sha256};

pub fn compile_material_instance_descriptor(
    descriptor: &MaterialInstanceDescriptor,
    shader_id: AssetId,
    shader: &MaterialShader,
) -> Result<MaterialInstance, String> {
    if descriptor.schema != MATERIAL_INSTANCE_SCHEMA {
        return Err(format!(
            "material instance: unsupported version {}; expected {MATERIAL_INSTANCE_SCHEMA}",
            descriptor.schema
        ));
    }
    if descriptor.shader.is_nil() {
        return Err("material instance references a nil material shader".to_string());
    }
    if descriptor.shader.id() != shader_id {
        return Err(format!(
            "material instance references shader {}, but validation received {shader_id}",
            descriptor.shader.id()
        ));
    }
    if !shader.uniform_size.is_multiple_of(4) {
        return Err(format!(
            "material shader uniform size {} is not word aligned",
            shader.uniform_size
        ));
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
        return Err(format!(
            "material instance overrides unknown property '{unknown}'"
        ));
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
    override_value: Option<&MaterialPropertyValue>,
    words: &mut [u32],
    textures: &mut Vec<MaterialInstanceTexture>,
) -> Result<(), String> {
    match property {
        MaterialProperty::Float {
            name,
            offset,
            default,
        } => write_words(
            words,
            *offset,
            &[float_value(name, override_value, *default)?],
        ),
        MaterialProperty::Vec2 {
            name,
            offset,
            default,
        } => write_words(
            words,
            *offset,
            &vector_value(name, override_value, default)?,
        ),
        MaterialProperty::Vec3 {
            name,
            offset,
            default,
        } => write_words(
            words,
            *offset,
            &vector_value(name, override_value, default)?,
        ),
        MaterialProperty::Vec4 {
            name,
            offset,
            default,
        }
        | MaterialProperty::Color {
            name,
            offset,
            default,
        } => write_words(
            words,
            *offset,
            &vector_value(name, override_value, default)?,
        ),
        MaterialProperty::Sint {
            name,
            offset,
            default,
        } => {
            let value = match override_value {
                None => *default,
                Some(MaterialPropertyValue::Integer(value)) => i32::try_from(*value)
                    .map_err(|_| format!("material property '{name}' is outside the i32 range"))?,
                Some(_) => return Err(type_error(name, "a signed integer")),
            };
            write_words(words, *offset, &[value as u32])
        }
        MaterialProperty::Uint {
            name,
            offset,
            default,
        } => {
            let value = match override_value {
                None => *default,
                Some(MaterialPropertyValue::Integer(value)) => u32::try_from(*value)
                    .map_err(|_| format!("material property '{name}' is outside the u32 range"))?,
                Some(_) => return Err(type_error(name, "an unsigned integer")),
            };
            write_words(words, *offset, &[value])
        }
        MaterialProperty::Bool {
            name,
            offset,
            default,
        } => {
            let value = match override_value {
                None => *default,
                Some(MaterialPropertyValue::Bool(value)) => *value,
                Some(_) => return Err(type_error(name, "a boolean")),
            };
            write_words(words, *offset, &[u32::from(value)])
        }
        MaterialProperty::Texture2d {
            name,
            binding,
            sampler_binding,
            color_space,
            default,
            ..
        } => {
            let texture = match override_value {
                None => *default,
                Some(MaterialPropertyValue::Texture2d(value)) => *value,
                Some(_) => return Err(type_error(name, "a texture asset reference")),
            };
            textures.push(MaterialInstanceTexture {
                name: name.clone(),
                binding: *binding,
                sampler_binding: *sampler_binding,
                color_space: *color_space,
                texture,
            });
            Ok(())
        }
    }
}

fn float_value(
    name: &str,
    value: Option<&MaterialPropertyValue>,
    default: f32,
) -> Result<u32, String> {
    let value = match value {
        None => default,
        Some(MaterialPropertyValue::Integer(value)) => checked_f32(name, *value as f64)?,
        Some(MaterialPropertyValue::Float(value)) => checked_f32(name, *value)?,
        Some(_) => return Err(type_error(name, "a number")),
    };
    Ok(value.to_bits())
}

fn vector_value<const N: usize>(
    name: &str,
    value: Option<&MaterialPropertyValue>,
    default: &[f32; N],
) -> Result<Vec<u32>, String> {
    let values = match value {
        None => return Ok(default.iter().map(|value| value.to_bits()).collect()),
        Some(MaterialPropertyValue::Vector(values)) if values.len() == N => values,
        Some(MaterialPropertyValue::Vector(values)) => {
            return Err(format!(
                "material property '{name}' requires {N} vector elements, found {}",
                values.len()
            ));
        }
        Some(_) => return Err(type_error(name, &format!("a {N}-element numeric vector"))),
    };
    values
        .iter()
        .map(|value| checked_f32(name, value.as_f64()).map(f32::to_bits))
        .collect()
}

fn checked_f32(name: &str, value: f64) -> Result<f32, String> {
    let narrowed = value as f32;
    if value.is_finite() && narrowed.is_finite() {
        Ok(narrowed)
    } else {
        Err(format!(
            "material property '{name}' contains a non-finite or out-of-range number"
        ))
    }
}

fn write_words(words: &mut [u32], offset: u32, values: &[u32]) -> Result<(), String> {
    if !offset.is_multiple_of(4) {
        return Err(format!(
            "material uniform offset {offset} is not word aligned"
        ));
    }
    let start = offset as usize / 4;
    let end = start + values.len();
    let Some(destination) = words.get_mut(start..end) else {
        return Err(format!(
            "material uniform write at byte {offset} exceeds its {}-byte buffer",
            words.len() * 4
        ));
    };
    destination.copy_from_slice(values);
    Ok(())
}

fn type_error(name: &str, expected: &str) -> String {
    format!("material property '{name}' requires {expected}")
}

fn value_digest(
    shader: &MaterialShader,
    uniform_words: &[u32],
    textures: &[MaterialInstanceTexture],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hash_field(&mut hasher, b"acacia-material-instance-values-v1");
    hash_field(&mut hasher, &shader.descriptor_digest);
    for word in uniform_words {
        hash_field(&mut hasher, &word.to_le_bytes());
    }
    for texture in textures {
        hash_field(&mut hasher, texture.name.as_bytes());
        hash_field(&mut hasher, &texture.binding.to_le_bytes());
        hash_field(&mut hasher, &texture.sampler_binding.to_le_bytes());
        let color_space = match texture.color_space {
            acacia_material::MaterialTextureColorSpace::Srgb => 0,
            acacia_material::MaterialTextureColorSpace::Linear => 1,
        };
        hash_field(&mut hasher, &[color_space]);
        hash_field(&mut hasher, &texture.texture.to_bytes());
    }
    let mut digest: [u8; 32] = hasher.finalize().into();
    if digest == [0; 32] {
        digest[0] = 1;
    }
    digest
}

fn hash_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value);
}

#[cfg(test)]
#[path = "tests/material_instance/mod.rs"]
mod tests;
