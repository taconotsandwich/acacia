use acacia_core::color::srgb_to_linear;
use acacia_core::{
    Asset, AssetId, AssetRef, Color, CompareFunction, FrontFace, Resource, TextureColorSpace, Vector2, Vector3, Vector4,
};
use acacia_rhi::ShaderStages;
use acacia_shader::Shader;
use acacia_value::{Value, ValueShape};
use serde::{Deserialize, Serialize};

use super::{MaterialPassTag, TextureSampler};

mod render;
pub use render::{
    MATERIAL_ALPHA_CUTOFF_FIELD, MATERIAL_DOUBLE_SIDED_FIELD, MaterialPbrLobes, MaterialShaderRender,
    MaterialShaderRenderDescriptor, MaterialSurfaceError, MaterialSurfaceState, MaterialSystemUniforms,
};

pub const MATERIAL_SHADER_SCHEMA: u32 = 0;

fn material_shader_schema() -> u32 {
    MATERIAL_SHADER_SCHEMA
}

/// The key of the material property `name`: the xxh64 hash of its name.
pub fn material_property_key(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}

/// The binding signature of `properties` in order, hashed under `domain`:
/// each property adds its kind, a colon, its name and a NUL.
pub fn material_binding_signature<'a>(
    domain: &[u8],
    properties: impl IntoIterator<Item = (MaterialPropertyKind, &'a str)>,
) -> u64 {
    let mut schema = xxhash_rust::xxh64::Xxh64::new(0);
    schema.update(domain);
    for (kind, name) in properties {
        schema.update(kind.as_str().as_bytes());
        schema.update(b":");
        schema.update(name.as_bytes());
        schema.update(&[0]);
    }
    schema.digest()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialShaderDescriptor {
    pub schema: u32,
    pub shader: AssetRef<Shader>,
    #[serde(default)]
    pub properties: Vec<MaterialPropertyDescriptor>,
    #[serde(default)]
    pub samplers: Vec<MaterialSamplerDescriptor>,
    #[serde(flatten)]
    pub render: MaterialShaderRenderDescriptor,
}

/// Error validating or packing a material property [`Value`] against its [`MaterialPropertyKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MaterialPropertyValueError {
    #[error(
        "expected {} ({}), got {}",
        expected.as_str(),
        expected.shape().as_str(),
        actual.as_str()
    )]
    ShapeMismatch {
        expected: MaterialPropertyKind,
        actual: ValueShape,
    },
    #[error("float property value must be finite in f32 range")]
    NonFiniteFloat,
    #[error("vec2 property value must be finite")]
    NonFiniteVec2,
    #[error("vec3 property value must be finite")]
    NonFiniteVec3,
    #[error("vec4 property value must be finite")]
    NonFiniteVec4,
    #[error("color property value must have finite components")]
    NonFiniteColor,
    #[error("int property value {value} is out of i32 range")]
    IntOutOfRange { value: i64 },
    #[error("uint property value {value} is out of u32 range")]
    UIntOutOfRange { value: i64 },
    #[error("texture property has no uniform payload")]
    TextureHasNoUniformPayload,
}

/// Reconciled shader property kind across WGSL bindings, `.acaciadata`, and C# scripts.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPropertyKind {
    Float = 0,
    Vec2 = 1,
    Vec3 = 2,
    Vec4 = 3,
    /// An sRGB color. The shader reads its red, green and blue as linear
    /// light and its alpha as it is; numbers and vectors reach it as they are.
    Color = 4,
    Int = 5,
    #[serde(rename = "uint")]
    UInt = 6,
    Bool = 7,
    Texture = 8,
}

impl MaterialPropertyKind {
    /// Decodes a numeric kind tag passed across FFI.
    pub const fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Float,
            1 => Self::Vec2,
            2 => Self::Vec3,
            3 => Self::Vec4,
            4 => Self::Color,
            5 => Self::Int,
            6 => Self::UInt,
            7 => Self::Bool,
            8 => Self::Texture,
            _ => return None,
        })
    }

    /// Returns the canonical `acacia-value` shape carried by this property kind.
    pub const fn shape(self) -> ValueShape {
        match self {
            Self::Float => ValueShape::Float,
            Self::Vec2 => ValueShape::Vec2,
            Self::Vec3 => ValueShape::Vec3,
            Self::Vec4 => ValueShape::Vec4,
            Self::Color => ValueShape::Color,
            Self::Int | Self::UInt => ValueShape::Int,
            Self::Bool => ValueShape::Bool,
            Self::Texture => ValueShape::Asset,
        }
    }

    /// Returns the schema and binding-signature token for this kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Vec4 => "vec4",
            Self::Color => "color",
            Self::Int => "int",
            Self::UInt => "uint",
            Self::Bool => "bool",
            Self::Texture => "texture",
        }
    }

    /// Returns the uniform buffer word count (`4`-byte slots), or `None` for textures.
    pub const fn uniform_word_count(self) -> Option<usize> {
        Some(match self {
            Self::Float | Self::Int | Self::UInt | Self::Bool => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Vec4 | Self::Color => 4,
            Self::Texture => return None,
        })
    }

    /// Returns the zero/nil fallback `Value` for omitted property defaults.
    pub fn default_value(self) -> Value {
        match self {
            Self::Texture => Value::Asset(AssetId::NIL),
            _ => Value::default_for(self.shape()),
        }
    }

    /// Validates that `value` matches this property kind's shape and scalar limits.
    pub fn validate_value(self, value: &Value) -> Result<(), MaterialPropertyValueError> {
        if value.shape() != self.shape() {
            return Err(MaterialPropertyValueError::ShapeMismatch {
                expected: self,
                actual: value.shape(),
            });
        }
        match (self, value) {
            (Self::Float, Value::Float(v)) => {
                if !v.is_finite() || !(*v as f32).is_finite() {
                    return Err(MaterialPropertyValueError::NonFiniteFloat);
                }
            }
            (Self::Vec2, Value::Vec2(v)) if !v.is_finite() => {
                return Err(MaterialPropertyValueError::NonFiniteVec2);
            }
            (Self::Vec3, Value::Vec3(v)) if !v.is_finite() => {
                return Err(MaterialPropertyValueError::NonFiniteVec3);
            }
            (Self::Vec4, Value::Vec4(v)) if !v.is_finite() => {
                return Err(MaterialPropertyValueError::NonFiniteVec4);
            }
            (Self::Color, Value::Color(c))
                if !(c.r().is_finite() && c.g().is_finite() && c.b().is_finite() && c.a().is_finite()) =>
            {
                return Err(MaterialPropertyValueError::NonFiniteColor);
            }
            (Self::Int, Value::Int(v)) => {
                i32::try_from(*v).map_err(|_| MaterialPropertyValueError::IntOutOfRange { value: *v })?;
            }
            (Self::UInt, Value::Int(v)) => {
                u32::try_from(*v).map_err(|_| MaterialPropertyValueError::UIntOutOfRange { value: *v })?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Packs a validated uniform `Value` into up to 4 little-endian `u32` uniform words.
    pub fn pack_uniform_words(self, value: &Value) -> Result<([u32; 4], usize), MaterialPropertyValueError> {
        let count = self
            .uniform_word_count()
            .ok_or(MaterialPropertyValueError::TextureHasNoUniformPayload)?;
        self.validate_value(value)?;
        let words = match (self, value) {
            (Self::Float, Value::Float(v)) => [(*v as f32).to_bits(), 0, 0, 0],
            (Self::Vec2, Value::Vec2(v)) => [v.x.to_bits(), v.y.to_bits(), 0, 0],
            (Self::Vec3, Value::Vec3(v)) => [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), 0],
            (Self::Vec4, Value::Vec4(v)) => [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), v.w.to_bits()],
            (Self::Color, Value::Color(c)) => [c.r().to_bits(), c.g().to_bits(), c.b().to_bits(), c.a().to_bits()],
            (Self::Int, Value::Int(v)) => [(*v as i32) as u32, 0, 0, 0],
            (Self::UInt, Value::Int(v)) => [*v as u32, 0, 0, 0],
            (Self::Bool, Value::Bool(b)) => [u32::from(*b), 0, 0, 0],
            _ => unreachable!("validate_value guarantees shape parity"),
        };
        Ok((words, count))
    }

    /// Decodes `words` back into a `Value` matching this property kind.
    pub fn unpack_uniform_words(self, words: &[u32]) -> Result<Value, &'static str> {
        let Some(expected) = self.uniform_word_count() else {
            return Err("texture properties must use the texture override API");
        };
        if words.len() != expected {
            return Err("uniform property word count does not match its value kind");
        }
        Ok(match self {
            Self::Float => Value::Float(f64::from(f32::from_bits(words[0]))),
            Self::Vec2 => Value::Vec2(Vector2::new(f32::from_bits(words[0]), f32::from_bits(words[1]))),
            Self::Vec3 => Value::Vec3(Vector3::new(
                f32::from_bits(words[0]),
                f32::from_bits(words[1]),
                f32::from_bits(words[2]),
            )),
            Self::Vec4 => Value::Vec4(Vector4::new(
                f32::from_bits(words[0]),
                f32::from_bits(words[1]),
                f32::from_bits(words[2]),
                f32::from_bits(words[3]),
            )),
            Self::Color => Value::Color(
                Color::try_new(
                    f32::from_bits(words[0]),
                    f32::from_bits(words[1]),
                    f32::from_bits(words[2]),
                    f32::from_bits(words[3]),
                )
                .ok_or("color channels must lie in 0..=1")?,
            ),
            Self::Int => Value::Int(i64::from(words[0] as i32)),
            Self::UInt => Value::Int(i64::from(words[0])),
            Self::Bool => Value::Bool(words[0] != 0),
            Self::Texture => unreachable!(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialPropertyDescriptor {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_name: Option<String>,
    pub kind: MaterialPropertyKind,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub sampler: Option<String>,
    #[serde(default)]
    pub color_space: Option<TextureColorSpace>,
}

fn default_depth_compare() -> CompareFunction {
    CompareFunction::LessEqual
}

impl MaterialPropertyDescriptor {
    pub fn shader_name(&self) -> &str {
        self.shader_name.as_deref().unwrap_or(&self.name)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn resolved_default(&self) -> Result<Value, MaterialPropertyValueError> {
        let value = self.default.clone().unwrap_or_else(|| self.kind.default_value());
        self.kind.validate_value(&value)?;
        Ok(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialSamplerDescriptor {
    pub name: String,
    #[serde(default)]
    pub state: TextureSampler,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialPassDescriptor {
    pub name: String,
    /// The pass's tag, authored under the `phase` key. A pass with no tag
    /// is the default forward pass.
    #[serde(rename = "phase", default)]
    pub tag: MaterialPassTag,
    pub vertex_entry: String,
    #[serde(default)]
    pub fragment_entry: Option<String>,
    #[serde(default)]
    pub cull: MaterialCullMode,
    #[serde(default)]
    pub front_face: FrontFace,
    #[serde(default = "default_depth_compare")]
    pub depth_compare: CompareFunction,
    #[serde(default)]
    pub depth_write: Option<bool>,
    #[serde(default)]
    pub blend: MaterialBlendMode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialCullMode {
    None,
    Front,
    #[default]
    Back,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialBlendMode {
    #[default]
    Opaque,
    Alpha,
    Premultiplied,
    Additive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialShader {
    #[serde(default = "material_shader_schema")]
    pub schema: u32,
    pub shader: AssetRef<Shader>,
    pub abi_digest: [u8; 32],
    pub interface_digest: [u8; 32],
    pub descriptor_digest: [u8; 32],
    pub uniform_size: u32,
    pub uniform_visibility: ShaderStages,
    pub properties: Vec<MaterialProperty>,
    pub samplers: Vec<MaterialSampler>,
    #[serde(flatten)]
    pub render: MaterialShaderRender,
}

impl MaterialShader {
    /// The words a uniform buffer holds for `words`, the values of this
    /// shader's properties: the red, green and blue of every sRGB color as
    /// linear light, and every other word as it is.
    pub fn linear_uniform_words(&self, words: &[u32]) -> Vec<u32> {
        let mut linear = words.to_vec();
        for property in &self.properties {
            let offset = (property.offset / 4) as usize;
            if property.kind == MaterialPropertyKind::Color
                && let Some(channels) = linear.get_mut(offset..offset + 3)
            {
                for channel in channels {
                    *channel = srgb_to_linear(f32::from_bits(*channel)).to_bits();
                }
            }
        }
        linear
    }
}

impl Resource for MaterialShader {}

impl Asset for MaterialShader {
    const TYPE_NAME: &'static str = "acacia.material.materialshader";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MaterialTextureBinding {
    pub binding: u32,
    pub sampler_binding: u32,
    pub visibility: ShaderStages,
    pub color_space: TextureColorSpace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialProperty {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_name: Option<String>,
    pub kind: MaterialPropertyKind,
    pub default: Value,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub texture: Option<MaterialTextureBinding>,
}

impl MaterialProperty {
    pub fn shader_name(&self) -> &str {
        self.shader_name.as_deref().unwrap_or(&self.name)
    }

    /// Builds a compiled uniform property entry.
    pub fn uniform(name: impl Into<String>, kind: MaterialPropertyKind, offset: u32, default: Value) -> Self {
        Self {
            name: name.into(),
            shader_name: None,
            kind,
            default,
            offset,
            texture: None,
        }
    }

    /// Builds a compiled texture binding property entry.
    pub fn texture_binding(name: impl Into<String>, default: AssetId, texture: MaterialTextureBinding) -> Self {
        Self {
            name: name.into(),
            shader_name: None,
            kind: MaterialPropertyKind::Texture,
            default: Value::Asset(default),
            offset: 0,
            texture: Some(texture),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind_name(&self) -> &'static str {
        self.kind.as_str()
    }

    pub fn uniform_range(&self) -> Option<std::ops::Range<u32>> {
        let size = self.kind.uniform_word_count()? as u32 * 4;
        Some(self.offset..self.offset.saturating_add(size))
    }

    pub fn texture_default(&self) -> Option<AssetId> {
        match (self.kind, &self.default) {
            (MaterialPropertyKind::Texture, Value::Asset(id)) => Some(*id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialSampler {
    pub name: String,
    pub binding: u32,
    pub visibility: ShaderStages,
    pub state: TextureSampler,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialPass {
    pub name: String,
    pub tag: MaterialPassTag,
    pub vertex_entry: String,
    pub fragment_entry: Option<String>,
    pub cull: MaterialCullMode,
    pub front_face: FrontFace,
    pub depth_compare: CompareFunction,
    pub depth_write: bool,
    pub blend: MaterialBlendMode,
}
