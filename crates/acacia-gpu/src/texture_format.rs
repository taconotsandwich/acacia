/// Pixel format for render textures and runtime textures.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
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
    /// 32-bit float depth.
    Depth32Float = 9,
    /// 24-bit or 32-bit depth.
    Depth24Plus = 10,
    /// 24-bit or 32-bit depth with 8-bit stencil.
    Depth24PlusStencil8 = 11,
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
            Self::Rgba8UnormSrgb
            | Self::Rgba8Unorm
            | Self::R32Float
            | Self::Rg11B10Ufloat
            | Self::Rg16Float
            | Self::Depth32Float
            | Self::Depth24Plus
            | Self::Depth24PlusStencil8 => 4,
            Self::Rgba16Float => 8,
            Self::Rgba32Float => 16,
            Self::Rg8Unorm => 2,
            Self::R8Unorm => 1,
        }
    }
}

#[cfg(test)]
#[path = "tests/texture_format/mod.rs"]
mod tests;
