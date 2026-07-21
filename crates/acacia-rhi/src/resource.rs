use bitflags::bitflags;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Extent3d {
    pub width: u32,
    pub height: u32,
    pub depth_or_array_layers: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Origin3d {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryIntent {
    GpuOnly,
    CpuWriteOnce,
    CpuWriteOften,
    CpuReadback,
    TransientAttachment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureDimension {
    D1,
    D2,
    D3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureViewDimension {
    D1,
    D2,
    D2Array,
    Cube,
    CubeArray,
    D3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureAspect {
    All,
    StencilOnly,
    DepthOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AstcBlock {
    B4x4,
    B5x4,
    B5x5,
    B6x5,
    B6x6,
    B8x5,
    B8x6,
    B8x8,
    B10x5,
    B10x6,
    B10x8,
    B10x10,
    B12x10,
    B12x12,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AstcChannel {
    Unorm,
    UnormSrgb,
    Hdr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TextureFormat {
    R8Unorm,
    R8Snorm,
    R8Uint,
    R8Sint,
    R16Uint,
    R16Sint,
    R16Unorm,
    R16Snorm,
    R16Float,
    Rg8Unorm,
    Rg8Snorm,
    Rg8Uint,
    Rg8Sint,
    R32Uint,
    R32Sint,
    R32Float,
    Rg16Uint,
    Rg16Sint,
    Rg16Unorm,
    Rg16Snorm,
    Rg16Float,
    Rgba8Unorm,
    Rgba8UnormSrgb,
    Rgba8Snorm,
    Rgba8Uint,
    Rgba8Sint,
    Bgra8Unorm,
    Bgra8UnormSrgb,
    Rgb10a2Uint,
    Rgb10a2Unorm,
    Rg11b10Ufloat,
    Rg32Uint,
    Rg32Sint,
    Rg32Float,
    Rgba16Uint,
    Rgba16Sint,
    Rgba16Unorm,
    Rgba16Snorm,
    Rgba16Float,
    Rgba32Uint,
    Rgba32Sint,
    Rgba32Float,
    Stencil8,
    Depth16Unorm,
    Depth24Plus,
    Depth24PlusStencil8,
    Depth32Float,
    Depth32FloatStencil8,
    Bc1RgbaUnorm,
    Bc1RgbaUnormSrgb,
    Bc2RgbaUnorm,
    Bc2RgbaUnormSrgb,
    Bc3RgbaUnorm,
    Bc3RgbaUnormSrgb,
    Bc4RUnorm,
    Bc4RSnorm,
    Bc5RgUnorm,
    Bc5RgSnorm,
    Bc6hRgbUfloat,
    Bc6hRgbFloat,
    Bc7RgbaUnorm,
    Bc7RgbaUnormSrgb,
    Etc2Rgb8Unorm,
    Etc2Rgb8UnormSrgb,
    Etc2Rgb8A1Unorm,
    Etc2Rgb8A1UnormSrgb,
    Etc2Rgba8Unorm,
    Etc2Rgba8UnormSrgb,
    EacR11Unorm,
    EacR11Snorm,
    EacRg11Unorm,
    EacRg11Snorm,
    Astc {
        block: AstcBlock,
        channel: AstcChannel,
    },
}

impl TextureFormat {
    #[must_use]
    pub const fn stable_code(self) -> u16 {
        match self {
            Self::R8Unorm => 0,
            Self::R8Snorm => 1,
            Self::R8Uint => 2,
            Self::R8Sint => 3,
            Self::R16Uint => 4,
            Self::R16Sint => 5,
            Self::R16Unorm => 6,
            Self::R16Snorm => 7,
            Self::R16Float => 8,
            Self::Rg8Unorm => 9,
            Self::Rg8Snorm => 10,
            Self::Rg8Uint => 11,
            Self::Rg8Sint => 12,
            Self::R32Uint => 13,
            Self::R32Sint => 14,
            Self::R32Float => 15,
            Self::Rg16Uint => 16,
            Self::Rg16Sint => 17,
            Self::Rg16Unorm => 18,
            Self::Rg16Snorm => 19,
            Self::Rg16Float => 20,
            Self::Rgba8Unorm => 21,
            Self::Rgba8UnormSrgb => 22,
            Self::Rgba8Snorm => 23,
            Self::Rgba8Uint => 24,
            Self::Rgba8Sint => 25,
            Self::Bgra8Unorm => 26,
            Self::Bgra8UnormSrgb => 27,
            Self::Rgb10a2Uint => 28,
            Self::Rgb10a2Unorm => 29,
            Self::Rg11b10Ufloat => 30,
            Self::Rg32Uint => 31,
            Self::Rg32Sint => 32,
            Self::Rg32Float => 33,
            Self::Rgba16Uint => 34,
            Self::Rgba16Sint => 35,
            Self::Rgba16Unorm => 36,
            Self::Rgba16Snorm => 37,
            Self::Rgba16Float => 38,
            Self::Rgba32Uint => 39,
            Self::Rgba32Sint => 40,
            Self::Rgba32Float => 41,
            Self::Stencil8 => 42,
            Self::Depth16Unorm => 43,
            Self::Depth24Plus => 44,
            Self::Depth24PlusStencil8 => 45,
            Self::Depth32Float => 46,
            Self::Depth32FloatStencil8 => 47,
            Self::Bc1RgbaUnorm => 48,
            Self::Bc1RgbaUnormSrgb => 49,
            Self::Bc2RgbaUnorm => 50,
            Self::Bc2RgbaUnormSrgb => 51,
            Self::Bc3RgbaUnorm => 52,
            Self::Bc3RgbaUnormSrgb => 53,
            Self::Bc4RUnorm => 54,
            Self::Bc4RSnorm => 55,
            Self::Bc5RgUnorm => 56,
            Self::Bc5RgSnorm => 57,
            Self::Bc6hRgbUfloat => 58,
            Self::Bc6hRgbFloat => 59,
            Self::Bc7RgbaUnorm => 60,
            Self::Bc7RgbaUnormSrgb => 61,
            Self::Etc2Rgb8Unorm => 62,
            Self::Etc2Rgb8UnormSrgb => 63,
            Self::Etc2Rgb8A1Unorm => 64,
            Self::Etc2Rgb8A1UnormSrgb => 65,
            Self::Etc2Rgba8Unorm => 66,
            Self::Etc2Rgba8UnormSrgb => 67,
            Self::EacR11Unorm => 68,
            Self::EacR11Snorm => 69,
            Self::EacRg11Unorm => 70,
            Self::EacRg11Snorm => 71,
            Self::Astc { block, channel } => {
                0x100 + block.stable_index() * 3 + channel.stable_index()
            }
        }
    }

    #[must_use]
    pub const fn from_stable_code(code: u16) -> Option<Self> {
        let fixed = match code {
            0 => Self::R8Unorm,
            1 => Self::R8Snorm,
            2 => Self::R8Uint,
            3 => Self::R8Sint,
            4 => Self::R16Uint,
            5 => Self::R16Sint,
            6 => Self::R16Unorm,
            7 => Self::R16Snorm,
            8 => Self::R16Float,
            9 => Self::Rg8Unorm,
            10 => Self::Rg8Snorm,
            11 => Self::Rg8Uint,
            12 => Self::Rg8Sint,
            13 => Self::R32Uint,
            14 => Self::R32Sint,
            15 => Self::R32Float,
            16 => Self::Rg16Uint,
            17 => Self::Rg16Sint,
            18 => Self::Rg16Unorm,
            19 => Self::Rg16Snorm,
            20 => Self::Rg16Float,
            21 => Self::Rgba8Unorm,
            22 => Self::Rgba8UnormSrgb,
            23 => Self::Rgba8Snorm,
            24 => Self::Rgba8Uint,
            25 => Self::Rgba8Sint,
            26 => Self::Bgra8Unorm,
            27 => Self::Bgra8UnormSrgb,
            28 => Self::Rgb10a2Uint,
            29 => Self::Rgb10a2Unorm,
            30 => Self::Rg11b10Ufloat,
            31 => Self::Rg32Uint,
            32 => Self::Rg32Sint,
            33 => Self::Rg32Float,
            34 => Self::Rgba16Uint,
            35 => Self::Rgba16Sint,
            36 => Self::Rgba16Unorm,
            37 => Self::Rgba16Snorm,
            38 => Self::Rgba16Float,
            39 => Self::Rgba32Uint,
            40 => Self::Rgba32Sint,
            41 => Self::Rgba32Float,
            42 => Self::Stencil8,
            43 => Self::Depth16Unorm,
            44 => Self::Depth24Plus,
            45 => Self::Depth24PlusStencil8,
            46 => Self::Depth32Float,
            47 => Self::Depth32FloatStencil8,
            48 => Self::Bc1RgbaUnorm,
            49 => Self::Bc1RgbaUnormSrgb,
            50 => Self::Bc2RgbaUnorm,
            51 => Self::Bc2RgbaUnormSrgb,
            52 => Self::Bc3RgbaUnorm,
            53 => Self::Bc3RgbaUnormSrgb,
            54 => Self::Bc4RUnorm,
            55 => Self::Bc4RSnorm,
            56 => Self::Bc5RgUnorm,
            57 => Self::Bc5RgSnorm,
            58 => Self::Bc6hRgbUfloat,
            59 => Self::Bc6hRgbFloat,
            60 => Self::Bc7RgbaUnorm,
            61 => Self::Bc7RgbaUnormSrgb,
            62 => Self::Etc2Rgb8Unorm,
            63 => Self::Etc2Rgb8UnormSrgb,
            64 => Self::Etc2Rgb8A1Unorm,
            65 => Self::Etc2Rgb8A1UnormSrgb,
            66 => Self::Etc2Rgba8Unorm,
            67 => Self::Etc2Rgba8UnormSrgb,
            68 => Self::EacR11Unorm,
            69 => Self::EacR11Snorm,
            70 => Self::EacRg11Unorm,
            71 => Self::EacRg11Snorm,
            _ => return Self::astc_from_stable_code(code),
        };
        Some(fixed)
    }

    const fn astc_from_stable_code(code: u16) -> Option<Self> {
        if code < 0x100 || code >= 0x100 + 14 * 3 {
            return None;
        }
        let value = code - 0x100;
        let block = match AstcBlock::from_stable_index(value / 3) {
            Some(block) => block,
            None => return None,
        };
        let channel = match AstcChannel::from_stable_index(value % 3) {
            Some(channel) => channel,
            None => return None,
        };
        Some(Self::Astc { block, channel })
    }

    #[must_use]
    pub const fn is_srgb(self) -> bool {
        matches!(
            self,
            Self::Rgba8UnormSrgb
                | Self::Bgra8UnormSrgb
                | Self::Bc1RgbaUnormSrgb
                | Self::Bc2RgbaUnormSrgb
                | Self::Bc3RgbaUnormSrgb
                | Self::Bc7RgbaUnormSrgb
                | Self::Etc2Rgb8UnormSrgb
                | Self::Etc2Rgb8A1UnormSrgb
                | Self::Etc2Rgba8UnormSrgb
                | Self::Astc {
                    channel: AstcChannel::UnormSrgb,
                    ..
                }
        )
    }

    #[must_use]
    pub const fn is_depth_stencil(self) -> bool {
        matches!(
            self,
            Self::Stencil8
                | Self::Depth16Unorm
                | Self::Depth24Plus
                | Self::Depth24PlusStencil8
                | Self::Depth32Float
                | Self::Depth32FloatStencil8
        )
    }
}

impl AstcBlock {
    const fn stable_index(self) -> u16 {
        match self {
            Self::B4x4 => 0,
            Self::B5x4 => 1,
            Self::B5x5 => 2,
            Self::B6x5 => 3,
            Self::B6x6 => 4,
            Self::B8x5 => 5,
            Self::B8x6 => 6,
            Self::B8x8 => 7,
            Self::B10x5 => 8,
            Self::B10x6 => 9,
            Self::B10x8 => 10,
            Self::B10x10 => 11,
            Self::B12x10 => 12,
            Self::B12x12 => 13,
        }
    }

    const fn from_stable_index(index: u16) -> Option<Self> {
        Some(match index {
            0 => Self::B4x4,
            1 => Self::B5x4,
            2 => Self::B5x5,
            3 => Self::B6x5,
            4 => Self::B6x6,
            5 => Self::B8x5,
            6 => Self::B8x6,
            7 => Self::B8x8,
            8 => Self::B10x5,
            9 => Self::B10x6,
            10 => Self::B10x8,
            11 => Self::B10x10,
            12 => Self::B12x10,
            13 => Self::B12x12,
            _ => return None,
        })
    }
}

impl AstcChannel {
    const fn stable_index(self) -> u16 {
        match self {
            Self::Unorm => 0,
            Self::UnormSrgb => 1,
            Self::Hdr => 2,
        }
    }

    const fn from_stable_index(index: u16) -> Option<Self> {
        Some(match index {
            0 => Self::Unorm,
            1 => Self::UnormSrgb,
            2 => Self::Hdr,
            _ => return None,
        })
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct BufferUsages: u32 {
        const MAP_READ = 1 << 0;
        const MAP_WRITE = 1 << 1;
        const COPY_SRC = 1 << 2;
        const COPY_DST = 1 << 3;
        const INDEX = 1 << 4;
        const VERTEX = 1 << 5;
        const UNIFORM = 1 << 6;
        const STORAGE = 1 << 7;
        const INDIRECT = 1 << 8;
        const QUERY_RESOLVE = 1 << 9;
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct TextureFormatFeatures: u16 {
        const FILTERABLE = 1 << 0;
        const BLENDABLE = 1 << 1;
        const MULTISAMPLE_X2 = 1 << 2;
        const MULTISAMPLE_X4 = 1 << 3;
        const MULTISAMPLE_X8 = 1 << 4;
        const MULTISAMPLE_X16 = 1 << 5;
        const MULTISAMPLE_RESOLVE = 1 << 6;
        const STORAGE_READ_ONLY = 1 << 7;
        const STORAGE_WRITE_ONLY = 1 << 8;
        const STORAGE_READ_WRITE = 1 << 9;
        const COMPRESSED = 1 << 10;
        const STORAGE_ATOMIC = 1 << 11;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextureFormatCapabilities {
    pub format: TextureFormat,
    pub allowed_usages: TextureUsages,
    pub features: TextureFormatFeatures,
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct TextureUsages: u32 {
        const COPY_SRC = 1 << 0;
        const COPY_DST = 1 << 1;
        const TEXTURE_BINDING = 1 << 2;
        const STORAGE_BINDING = 1 << 3;
        const RENDER_ATTACHMENT = 1 << 4;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BufferDescriptor {
    pub label: Option<String>,
    pub size: u64,
    pub usage: BufferUsages,
    pub memory: MemoryIntent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureDescriptor {
    pub label: Option<String>,
    pub size: Extent3d,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub dimension: TextureDimension,
    pub format: TextureFormat,
    pub usage: TextureUsages,
    pub memory: MemoryIntent,
    pub view_formats: Vec<TextureFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureViewDescriptor {
    pub label: Option<String>,
    pub format: Option<TextureFormat>,
    pub dimension: Option<TextureViewDimension>,
    pub aspect: TextureAspect,
    pub base_mip_level: u32,
    pub mip_level_count: Option<u32>,
    pub base_array_layer: u32,
    pub array_layer_count: Option<u32>,
}

impl Default for TextureViewDescriptor {
    fn default() -> Self {
        Self {
            label: None,
            format: None,
            dimension: None,
            aspect: TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AddressMode {
    ClampToEdge,
    Repeat,
    MirrorRepeat,
    ClampToBorder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilterMode {
    Nearest,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SamplerBorderColor {
    TransparentBlack,
    OpaqueBlack,
    OpaqueWhite,
    Zero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MipmapFilterMode {
    Nearest,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompareFunction {
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplerDescriptor {
    pub label: Option<String>,
    pub address_mode_u: AddressMode,
    pub address_mode_v: AddressMode,
    pub address_mode_w: AddressMode,
    pub mag_filter: FilterMode,
    pub min_filter: FilterMode,
    pub mipmap_filter: MipmapFilterMode,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub compare: Option<CompareFunction>,
    pub border_color: Option<SamplerBorderColor>,
    pub max_anisotropy: u16,
}

impl Default for SamplerDescriptor {
    fn default() -> Self {
        Self {
            label: None,
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            mipmap_filter: MipmapFilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare: None,
            border_color: None,
            max_anisotropy: 1,
        }
    }
}

#[cfg(test)]
mod tests;
