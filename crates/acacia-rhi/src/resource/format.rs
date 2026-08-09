use serde::{Deserialize, Serialize};

use super::TextureAspect;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureSampleClass {
    Float,
    Sint,
    Uint,
    Depth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureFormatFamily {
    pub linear: TextureFormat,
    pub srgb: Option<TextureFormat>,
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

    #[must_use]
    pub const fn block_dimensions(self) -> (u32, u32) {
        match self {
            Self::Bc1RgbaUnorm
            | Self::Bc1RgbaUnormSrgb
            | Self::Bc2RgbaUnorm
            | Self::Bc2RgbaUnormSrgb
            | Self::Bc3RgbaUnorm
            | Self::Bc3RgbaUnormSrgb
            | Self::Bc4RUnorm
            | Self::Bc4RSnorm
            | Self::Bc5RgUnorm
            | Self::Bc5RgSnorm
            | Self::Bc6hRgbUfloat
            | Self::Bc6hRgbFloat
            | Self::Bc7RgbaUnorm
            | Self::Bc7RgbaUnormSrgb
            | Self::Etc2Rgb8Unorm
            | Self::Etc2Rgb8UnormSrgb
            | Self::Etc2Rgb8A1Unorm
            | Self::Etc2Rgb8A1UnormSrgb
            | Self::Etc2Rgba8Unorm
            | Self::Etc2Rgba8UnormSrgb
            | Self::EacR11Unorm
            | Self::EacR11Snorm
            | Self::EacRg11Unorm
            | Self::EacRg11Snorm => (4, 4),
            Self::Astc { block, .. } => match block {
                AstcBlock::B4x4 => (4, 4),
                AstcBlock::B5x4 => (5, 4),
                AstcBlock::B5x5 => (5, 5),
                AstcBlock::B6x5 => (6, 5),
                AstcBlock::B6x6 => (6, 6),
                AstcBlock::B8x5 => (8, 5),
                AstcBlock::B8x6 => (8, 6),
                AstcBlock::B8x8 => (8, 8),
                AstcBlock::B10x5 => (10, 5),
                AstcBlock::B10x6 => (10, 6),
                AstcBlock::B10x8 => (10, 8),
                AstcBlock::B10x10 => (10, 10),
                AstcBlock::B12x10 => (12, 10),
                AstcBlock::B12x12 => (12, 12),
            },
            _ => (1, 1),
        }
    }
}

impl TextureFormat {
    #[must_use]
    pub const fn is_compressed(self) -> bool {
        !matches!(self.block_dimensions(), (1, 1))
    }

    #[must_use]
    pub const fn has_depth_aspect(self) -> bool {
        self.is_depth_stencil() && !matches!(self, Self::Stencil8)
    }

    #[must_use]
    pub const fn has_stencil_aspect(self) -> bool {
        matches!(
            self,
            Self::Stencil8 | Self::Depth24PlusStencil8 | Self::Depth32FloatStencil8
        )
    }

    #[must_use]
    pub const fn supports_aspect(self, aspect: TextureAspect) -> bool {
        match aspect {
            TextureAspect::All => true,
            TextureAspect::StencilOnly => self.has_stencil_aspect(),
            TextureAspect::DepthOnly => self.has_depth_aspect(),
        }
    }

    #[must_use]
    pub const fn view_family(self) -> TextureFormatFamily {
        let (linear, srgb) = match self {
            Self::Rgba8Unorm | Self::Rgba8UnormSrgb => {
                (Self::Rgba8Unorm, Some(Self::Rgba8UnormSrgb))
            }
            Self::Bgra8Unorm | Self::Bgra8UnormSrgb => {
                (Self::Bgra8Unorm, Some(Self::Bgra8UnormSrgb))
            }
            Self::Bc1RgbaUnorm | Self::Bc1RgbaUnormSrgb => {
                (Self::Bc1RgbaUnorm, Some(Self::Bc1RgbaUnormSrgb))
            }
            Self::Bc2RgbaUnorm | Self::Bc2RgbaUnormSrgb => {
                (Self::Bc2RgbaUnorm, Some(Self::Bc2RgbaUnormSrgb))
            }
            Self::Bc3RgbaUnorm | Self::Bc3RgbaUnormSrgb => {
                (Self::Bc3RgbaUnorm, Some(Self::Bc3RgbaUnormSrgb))
            }
            Self::Bc7RgbaUnorm | Self::Bc7RgbaUnormSrgb => {
                (Self::Bc7RgbaUnorm, Some(Self::Bc7RgbaUnormSrgb))
            }
            Self::Etc2Rgb8Unorm | Self::Etc2Rgb8UnormSrgb => {
                (Self::Etc2Rgb8Unorm, Some(Self::Etc2Rgb8UnormSrgb))
            }
            Self::Etc2Rgb8A1Unorm | Self::Etc2Rgb8A1UnormSrgb => {
                (Self::Etc2Rgb8A1Unorm, Some(Self::Etc2Rgb8A1UnormSrgb))
            }
            Self::Etc2Rgba8Unorm | Self::Etc2Rgba8UnormSrgb => {
                (Self::Etc2Rgba8Unorm, Some(Self::Etc2Rgba8UnormSrgb))
            }
            Self::Astc {
                block,
                channel: AstcChannel::Unorm,
            }
            | Self::Astc {
                block,
                channel: AstcChannel::UnormSrgb,
            } => (
                Self::Astc {
                    block,
                    channel: AstcChannel::Unorm,
                },
                Some(Self::Astc {
                    block,
                    channel: AstcChannel::UnormSrgb,
                }),
            ),
            _ => (self, None),
        };
        TextureFormatFamily { linear, srgb }
    }

    #[must_use]
    pub const fn sample_class(self, aspect: TextureAspect) -> Option<TextureSampleClass> {
        if !self.supports_aspect(aspect) {
            return None;
        }
        match aspect {
            TextureAspect::DepthOnly => Some(TextureSampleClass::Depth),
            TextureAspect::StencilOnly => Some(TextureSampleClass::Uint),
            TextureAspect::All if self.has_depth_aspect() => Some(TextureSampleClass::Depth),
            TextureAspect::All => Some(match self {
                Self::R8Uint
                | Self::R16Uint
                | Self::Rg8Uint
                | Self::R32Uint
                | Self::Rg16Uint
                | Self::Rgba8Uint
                | Self::Rgb10a2Uint
                | Self::Rg32Uint
                | Self::Rgba16Uint
                | Self::Rgba32Uint
                | Self::Stencil8 => TextureSampleClass::Uint,
                Self::R8Sint
                | Self::R16Sint
                | Self::Rg8Sint
                | Self::R32Sint
                | Self::Rg16Sint
                | Self::Rgba8Sint
                | Self::Rg32Sint
                | Self::Rgba16Sint
                | Self::Rgba32Sint => TextureSampleClass::Sint,
                _ => TextureSampleClass::Float,
            }),
        }
    }

    #[must_use]
    pub const fn block_copy_size(self, aspect: TextureAspect) -> Option<u32> {
        if !self.supports_aspect(aspect) {
            return None;
        }
        match (self, aspect) {
            (Self::Depth24PlusStencil8 | Self::Depth32FloatStencil8, TextureAspect::All) => None,
            (_, TextureAspect::StencilOnly) => Some(1),
            (_, TextureAspect::All | TextureAspect::DepthOnly) => match self {
                Self::Stencil8 => Some(1),
                Self::Depth16Unorm => Some(2),
                // A `depth24plus` depth aspect has an implementation-defined
                // layout, so it has no portable copy footprint and cannot take
                // part in a buffer-texture copy at all.
                Self::Depth24Plus | Self::Depth24PlusStencil8 => None,
                Self::Depth32Float | Self::Depth32FloatStencil8 => Some(4),
                Self::Bc1RgbaUnorm
                | Self::Bc1RgbaUnormSrgb
                | Self::Bc4RUnorm
                | Self::Bc4RSnorm
                | Self::Etc2Rgb8Unorm
                | Self::Etc2Rgb8UnormSrgb
                | Self::Etc2Rgb8A1Unorm
                | Self::Etc2Rgb8A1UnormSrgb
                | Self::EacR11Unorm
                | Self::EacR11Snorm => Some(8),
                _ if self.is_compressed() => Some(16),
                _ => self.color_attachment_bytes_per_sample(),
            },
        }
    }

    #[must_use]
    pub const fn color_attachment_bytes_per_sample(self) -> Option<u32> {
        match self {
            Self::R8Unorm | Self::R8Snorm | Self::R8Uint | Self::R8Sint => Some(1),
            Self::R16Uint
            | Self::R16Sint
            | Self::R16Unorm
            | Self::R16Snorm
            | Self::R16Float
            | Self::Rg8Unorm
            | Self::Rg8Snorm
            | Self::Rg8Uint
            | Self::Rg8Sint => Some(2),
            Self::R32Uint
            | Self::R32Sint
            | Self::R32Float
            | Self::Rg16Uint
            | Self::Rg16Sint
            | Self::Rg16Unorm
            | Self::Rg16Snorm
            | Self::Rg16Float
            | Self::Rgba8Unorm
            | Self::Rgba8UnormSrgb
            | Self::Rgba8Snorm
            | Self::Rgba8Uint
            | Self::Rgba8Sint
            | Self::Bgra8Unorm
            | Self::Bgra8UnormSrgb
            | Self::Rgb10a2Uint
            | Self::Rgb10a2Unorm
            | Self::Rg11b10Ufloat => Some(4),
            Self::Rg32Uint
            | Self::Rg32Sint
            | Self::Rg32Float
            | Self::Rgba16Uint
            | Self::Rgba16Sint
            | Self::Rgba16Unorm
            | Self::Rgba16Snorm
            | Self::Rgba16Float => Some(8),
            Self::Rgba32Uint | Self::Rgba32Sint | Self::Rgba32Float => Some(16),
            _ => None,
        }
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
