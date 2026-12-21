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
}
