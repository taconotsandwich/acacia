use acacia_rhi::TextureFormat as RhiTextureFormat;

/// Pixel format for render textures and runtime textures.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    /// 8-bit sRGB RGBA.
    Rgba8UnormSrgb = 0,
    /// 16-bit float RGBA.
    Rgba16Float = 1,
    /// 32-bit float single channel.
    R32Float = 2,
    /// 32-bit float RGBA.
    Rgba32Float = 3,
    /// Packed 11/11/10-bit unsigned float RGB.
    Rg11B10Ufloat = 4,
    /// 8-bit linear RGBA.
    Rgba8Unorm = 5,
    /// 8-bit linear RG.
    Rg8Unorm = 6,
    /// 8-bit linear R.
    R8Unorm = 7,
    /// 16-bit float RG.
    Rg16Float = 8,
}

impl TextureFormat {
    /// Try to convert a u8 discriminant to a format variant.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Rgba8UnormSrgb),
            1 => Some(Self::Rgba16Float),
            2 => Some(Self::R32Float),
            3 => Some(Self::Rgba32Float),
            4 => Some(Self::Rg11B10Ufloat),
            5 => Some(Self::Rgba8Unorm),
            6 => Some(Self::Rg8Unorm),
            7 => Some(Self::R8Unorm),
            8 => Some(Self::Rg16Float),
            _ => None,
        }
    }

    /// Whether this format is supported for offscreen render textures.
    pub const fn supports_render_texture(self) -> bool {
        matches!(
            self,
            Self::Rgba8UnormSrgb | Self::Rgba16Float | Self::R32Float | Self::Rgba32Float | Self::Rg11B10Ufloat
        )
    }

    /// Whether this format is supported for CPU-backed runtime textures.
    pub const fn supports_runtime_texture(self) -> bool {
        matches!(
            self,
            Self::Rgba8UnormSrgb
                | Self::Rgba16Float
                | Self::R32Float
                | Self::Rgba8Unorm
                | Self::Rg8Unorm
                | Self::R8Unorm
                | Self::Rg16Float
        )
    }

    /// Bytes per pixel for this format.
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgba8UnormSrgb | Self::Rgba8Unorm | Self::R32Float | Self::Rg11B10Ufloat | Self::Rg16Float => 4,
            Self::Rgba16Float => 8,
            Self::Rgba32Float => 16,
            Self::Rg8Unorm => 2,
            Self::R8Unorm => 1,
        }
    }

    /// Number of channels written or read by callers for this format.
    pub const fn user_channels(self) -> usize {
        match self {
            Self::Rgba8UnormSrgb | Self::Rgba16Float | Self::Rgba32Float | Self::Rgba8Unorm => 4,
            Self::Rg11B10Ufloat => 3,
            Self::Rg8Unorm | Self::Rg16Float => 2,
            Self::R32Float | Self::R8Unorm => 1,
        }
    }

    /// Convert to the corresponding RHI texture format.
    pub const fn color_format(self) -> RhiTextureFormat {
        match self {
            Self::Rgba8UnormSrgb => RhiTextureFormat::Rgba8UnormSrgb,
            Self::Rgba16Float => RhiTextureFormat::Rgba16Float,
            Self::R32Float => RhiTextureFormat::R32Float,
            Self::Rgba32Float => RhiTextureFormat::Rgba32Float,
            Self::Rg11B10Ufloat => RhiTextureFormat::Rg11b10Ufloat,
            Self::Rgba8Unorm => RhiTextureFormat::Rgba8Unorm,
            Self::Rg8Unorm => RhiTextureFormat::Rg8Unorm,
            Self::R8Unorm => RhiTextureFormat::R8Unorm,
            Self::Rg16Float => RhiTextureFormat::Rg16Float,
        }
    }

    /// Convert from an RHI texture format, if it maps to a public texture format.
    pub const fn from_color_format(format: RhiTextureFormat) -> Option<Self> {
        match format {
            RhiTextureFormat::Rgba8UnormSrgb => Some(Self::Rgba8UnormSrgb),
            RhiTextureFormat::Rgba16Float => Some(Self::Rgba16Float),
            RhiTextureFormat::R32Float => Some(Self::R32Float),
            RhiTextureFormat::Rgba32Float => Some(Self::Rgba32Float),
            RhiTextureFormat::Rg11b10Ufloat => Some(Self::Rg11B10Ufloat),
            RhiTextureFormat::Rgba8Unorm => Some(Self::Rgba8Unorm),
            RhiTextureFormat::Rg8Unorm => Some(Self::Rg8Unorm),
            RhiTextureFormat::R8Unorm => Some(Self::R8Unorm),
            RhiTextureFormat::Rg16Float => Some(Self::Rg16Float),
            _ => None,
        }
    }
}
