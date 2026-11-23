use std::fmt;

use acacia_core::{Asset, AssetId, Resource, TextureColorSpace};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

#[cfg(feature = "graph-authoring")]
use crate::byte_codec::Writer;
use crate::byte_codec::{CodecError, Reader};

const MAGIC: &[u8; 4] = b"ASGR";
const VERSION: u16 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderGraphMaster {
    Unlit,
    Pbr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderGraphPropertyType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Color,
    Texture2D,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderGraphUniform {
    pub name: String,
    pub property_type: ShaderGraphPropertyType,
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderGraphTexture {
    pub name: String,
    pub property_type: ShaderGraphPropertyType,
    pub texture_binding: u32,
    pub sampler_binding: u32,
    pub color_space: TextureColorSpace,
    pub default_asset: Option<AssetId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderGraphReflection {
    pub master: ShaderGraphMaster,
    pub uniform_size: u32,
    pub alpha_cutoff_offset: u32,
    pub uniform_defaults: Vec<u8>,
    pub uniforms: Vec<ShaderGraphUniform>,
    pub textures: Vec<ShaderGraphTexture>,
}

impl Resource for ShaderGraphReflection {}
impl Asset for ShaderGraphReflection {
    const TYPE_NAME: &'static str = "acacia.shader.shadergraphreflection";
}

impl ShaderGraphReflection {
    pub const SUBASSET_FRAGMENT: &'static str = "graph/reflection.shader-reflection";

    #[cfg(feature = "graph-authoring")]
    pub(crate) fn encode(&self) -> Result<Vec<u8>, ShaderGraphReflectionError> {
        let uniform_size = usize::try_from(self.uniform_size)
            .map_err(|_| ShaderGraphReflectionError::new("uniform size exceeds usize"))?;
        if self.uniform_defaults.len() != uniform_size {
            return Err(ShaderGraphReflectionError::new(
                "uniform defaults length does not match uniform size",
            ));
        }

        let mut writer = Writer::<ShaderGraphReflectionError>::default();
        writer.bytes(MAGIC);
        writer.u16(VERSION);
        writer.u8(match self.master {
            ShaderGraphMaster::Unlit => 0,
            ShaderGraphMaster::Pbr => 1,
        });
        writer.u32(self.uniform_size);
        writer.u32(self.alpha_cutoff_offset);
        writer.count(self.uniform_defaults.len(), "uniform defaults length")?;
        writer.bytes(&self.uniform_defaults);
        writer.count(self.uniforms.len(), "uniform count")?;
        for field in &self.uniforms {
            writer.string(&field.name, "uniform name")?;
            writer.u8(property_type_code(field.property_type));
            writer.u32(field.offset);
            writer.u32(field.size);
        }
        writer.count(self.textures.len(), "texture count")?;
        for texture in &self.textures {
            writer.string(&texture.name, "texture name")?;
            writer.u8(property_type_code(texture.property_type));
            writer.u32(texture.texture_binding);
            writer.u32(texture.sampler_binding);
            writer.u8(match texture.color_space {
                TextureColorSpace::Srgb => 0,
                TextureColorSpace::Linear => 1,
            });
            if texture.default_asset == Some(AssetId::NIL) {
                return Err(ShaderGraphReflectionError::new("default texture asset cannot be nil"));
            }
            let default_asset = texture.default_asset.map(|asset| asset.to_string());
            writer.optional_string(default_asset.as_deref(), "default texture asset")?;
        }
        Ok(writer.into_vec())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ShaderGraphReflectionError> {
        let mut reader = Reader::<ShaderGraphReflectionError>::new(bytes);
        if reader.array::<4>("reflection magic")? != *MAGIC {
            return Err(ShaderGraphReflectionError::new(
                "magic is not a shader graph reflection",
            ));
        }
        if reader.u16("reflection version")? != VERSION {
            return Err(ShaderGraphReflectionError::new(
                "unsupported shader graph reflection version",
            ));
        }
        let master = match reader.u8("graph master")? {
            0 => ShaderGraphMaster::Unlit,
            1 => ShaderGraphMaster::Pbr,
            _ => return Err(ShaderGraphReflectionError::new("invalid graph master")),
        };
        let uniform_size = reader.u32("uniform size")?;
        let alpha_cutoff_offset = reader.u32("alpha cutoff offset")?;
        if !alpha_cutoff_offset.is_multiple_of(4)
            || alpha_cutoff_offset.checked_add(4).is_none_or(|end| end > uniform_size)
        {
            return Err(ShaderGraphReflectionError::new("invalid alpha cutoff uniform offset"));
        }
        let uniform_defaults_len = reader.count("uniform defaults length", 1)?;
        let expected_defaults_len =
            usize::try_from(uniform_size).map_err(|_| ShaderGraphReflectionError::new("uniform size exceeds usize"))?;
        if uniform_defaults_len != expected_defaults_len {
            return Err(ShaderGraphReflectionError::new(
                "uniform defaults length does not match uniform size",
            ));
        }
        let uniform_defaults = reader.bytes(uniform_defaults_len, "uniform defaults")?.to_vec();
        let uniform_count = reader.count("uniform count", 1)?;
        let mut uniforms = Vec::with_capacity(uniform_count);
        for _ in 0..uniform_count {
            let name = reader.string("property name")?;
            let property_type = decode_property_type(reader.u8("property type")?)?;
            if property_type == ShaderGraphPropertyType::Texture2D {
                return Err(ShaderGraphReflectionError::new("uniform field uses a texture type"));
            }
            let offset = reader.u32("uniform offset")?;
            let size = reader.u32("uniform field size")?;
            let end = offset
                .checked_add(size)
                .ok_or_else(|| ShaderGraphReflectionError::new("uniform field overflows"))?;
            if name.is_empty() || size == 0 || end > uniform_size {
                return Err(ShaderGraphReflectionError::new("invalid reflected uniform field"));
            }
            uniforms.push(ShaderGraphUniform {
                name,
                property_type,
                offset,
                size,
            });
        }
        let texture_count = reader.count("texture count", 15)?;
        let mut textures = Vec::with_capacity(texture_count);
        for _ in 0..texture_count {
            let name = reader.string("property name")?;
            let property_type = decode_property_type(reader.u8("property type")?)?;
            if property_type != ShaderGraphPropertyType::Texture2D {
                return Err(ShaderGraphReflectionError::new("texture slot uses a uniform type"));
            }
            let texture_binding = reader.u32("texture binding")?;
            let sampler_binding = reader.u32("sampler binding")?;
            let color_space = match reader.u8("texture colour space")? {
                0 => TextureColorSpace::Srgb,
                1 => TextureColorSpace::Linear,
                _ => return Err(ShaderGraphReflectionError::new("invalid texture colour space")),
            };
            let default_asset = read_default_asset(&mut reader)?;
            if name.is_empty() || sampler_binding != texture_binding.saturating_add(1) {
                return Err(ShaderGraphReflectionError::new("invalid reflected texture slot"));
            }
            textures.push(ShaderGraphTexture {
                name,
                property_type,
                texture_binding,
                sampler_binding,
                color_space,
                default_asset,
            });
        }
        if !reader.is_empty() {
            return Err(ShaderGraphReflectionError::new(
                "trailing bytes after shader graph reflection",
            ));
        }
        Ok(Self {
            master,
            uniform_size,
            alpha_cutoff_offset,
            uniform_defaults,
            uniforms,
            textures,
        })
    }

    pub fn uniform(&self, name: &str) -> Option<&ShaderGraphUniform> {
        self.uniforms.iter().find(|field| field.name == name)
    }

    pub fn texture(&self, name: &str) -> Option<&ShaderGraphTexture> {
        self.textures.iter().find(|texture| texture.name == name)
    }
}

pub struct ShaderGraphReflectionLoader;

impl AssetLoader for ShaderGraphReflectionLoader {
    type Asset = ShaderGraphReflection;

    fn load(&self, bytes: &[u8], context: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let reflection =
            ShaderGraphReflection::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        for texture in &reflection.textures {
            if let Some(asset) = texture.default_asset {
                context.add_dependency(asset);
            }
        }
        Ok(reflection)
    }

    fn extensions(&self) -> &[&str] {
        &["shader-reflection"]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderGraphReflectionError {
    reason: String,
}

impl ShaderGraphReflectionError {
    fn new(reason: impl Into<String>) -> Self {
        Self { reason: reason.into() }
    }
}

impl fmt::Display for ShaderGraphReflectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid shader graph reflection: {}", self.reason)
    }
}

impl std::error::Error for ShaderGraphReflectionError {}

impl CodecError for ShaderGraphReflectionError {
    fn from_codec_message(reason: String) -> Self {
        Self::new(reason)
    }
}

#[cfg(feature = "graph-authoring")]
fn property_type_code(property_type: ShaderGraphPropertyType) -> u8 {
    match property_type {
        ShaderGraphPropertyType::Float => 0,
        ShaderGraphPropertyType::Vec2 => 1,
        ShaderGraphPropertyType::Vec3 => 2,
        ShaderGraphPropertyType::Vec4 => 3,
        ShaderGraphPropertyType::Color => 4,
        ShaderGraphPropertyType::Texture2D => 5,
    }
}

fn decode_property_type(value: u8) -> Result<ShaderGraphPropertyType, ShaderGraphReflectionError> {
    match value {
        0 => Ok(ShaderGraphPropertyType::Float),
        1 => Ok(ShaderGraphPropertyType::Vec2),
        2 => Ok(ShaderGraphPropertyType::Vec3),
        3 => Ok(ShaderGraphPropertyType::Vec4),
        4 => Ok(ShaderGraphPropertyType::Color),
        5 => Ok(ShaderGraphPropertyType::Texture2D),
        _ => Err(ShaderGraphReflectionError::new("unknown shader graph property type")),
    }
}

fn read_default_asset(
    reader: &mut Reader<'_, ShaderGraphReflectionError>,
) -> Result<Option<AssetId>, ShaderGraphReflectionError> {
    let asset = reader
        .optional_string("default texture asset marker")?
        .map(|value| value.parse())
        .transpose()
        .map_err(|_| ShaderGraphReflectionError::new("invalid default texture asset"))?;
    if asset == Some(AssetId::NIL) {
        return Err(ShaderGraphReflectionError::new("default texture asset cannot be nil"));
    }
    Ok(asset)
}

#[cfg(all(test, feature = "graph-authoring"))]
#[path = "tests/graph_reflection/mod.rs"]
mod tests;
