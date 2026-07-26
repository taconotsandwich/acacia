use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFilter {
    Nearest,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureWrap {
    Clamp,
    Repeat,
    Mirror,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureCompression {
    None,
    Auto,
    Bc7,
    Astc4x4,
    Etc2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureColorSpace {
    Srgb,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteMode {
    Single,
    Grid,
    Manual,
    Polygon,
    Automatic,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureSettings {
    pub filter: TextureFilter,
    pub wrap: TextureWrap,
    pub generate_mips: bool,
    pub max_size: u32,
    pub compression: TextureCompression,
    pub color_space: TextureColorSpace,
    pub premultiply: bool,
    pub normal_map: bool,
    pub sibling_normal: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridSlicing {
    pub cell_size: [u32; 2],
    pub padding: u32,
    pub offset: [u32; 2],
    pub name_prefix: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolygonSlicing {
    pub sides: u32,
    pub outline: Vec<Vec<[f32; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomaticSlicing {
    pub min_alpha: u8,
    pub trim: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameEntry {
    pub id: String,
    pub name: String,
    pub rect: [u32; 4],
    pub pivot: [f32; 2],
    pub border: [f32; 4],
    pub outline: Vec<Vec<[f32; 2]>>,
    pub physics: Vec<Vec<[f32; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteSettings {
    pub pixels_per_unit: f32,
    pub pivot: [f32; 2],
    pub border: [f32; 4],
    pub mode: SpriteMode,
    pub grid: GridSlicing,
    pub polygon: PolygonSlicing,
    pub automatic: AutomaticSlicing,
    pub frames: Vec<FrameEntry>,
}
