//! What a compiled Shader Graph exposes to the material that publishes it:
//! its master, and each property's public name beside the WGSL names that
//! hold it.

use acacia_core::{AssetId, TextureColorSpace, TextureWrapMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderGraphMaster {
    Unlit,
    Pbr { lobes: ShaderGraphPbrLobes },
}

/// The extension lobes a PBR graph's surface carries: each one whose inputs
/// on the output node any edge feeds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShaderGraphPbrLobes {
    pub clearcoat: bool,
    pub sheen: bool,
    pub specular: bool,
    pub anisotropy: bool,
    pub transmission: bool,
}

/// The value of a uniform property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShaderGraphValue {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Color([f32; 4]),
    Int(i32),
    UInt(u32),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderGraphUniform {
    /// The property's public name.
    pub name: String,
    /// The member of the material uniform struct holding it.
    pub shader_name: String,
    pub default: ShaderGraphValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderGraphTexture {
    /// The property's public name.
    pub name: String,
    /// The `texture_2d<f32>` global it samples.
    pub shader_name: String,
    /// The sampler global it samples with.
    pub sampler: String,
    pub color_space: TextureColorSpace,
    pub wrap_mode: TextureWrapMode,
    pub default_asset: Option<AssetId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderGraphReflection {
    pub master: ShaderGraphMaster,
    pub uniforms: Vec<ShaderGraphUniform>,
    pub textures: Vec<ShaderGraphTexture>,
}
