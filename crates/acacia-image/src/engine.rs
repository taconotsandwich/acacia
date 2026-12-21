//! Cross-crate engine helpers for CPU-side [`Texture`] buffers and mip chains.

use crate::{ImageFormat, ImageMip, ImageMipView, Texture};

/// Construct a CPU-side [`Texture`] from explicit extent, format, base mip, and mip chain.
pub fn texture_new(width: u32, height: u32, format: ImageFormat, data: Vec<u8>, mips: Vec<ImageMip>) -> Texture {
    Texture {
        width,
        height,
        format,
        data,
        mips,
    }
}

/// Pixel or block format of `texture`.
pub fn texture_format(texture: &Texture) -> ImageFormat {
    texture.format
}

/// Base mip bytes of `texture`.
pub fn texture_data(texture: &Texture) -> &[u8] {
    &texture.data
}

/// Mutable base mip bytes of `texture`.
pub fn texture_data_mut(texture: &mut Texture) -> &mut Vec<u8> {
    &mut texture.data
}

/// Additional mip levels (`level >= 1`) of `texture`.
pub fn texture_mips(texture: &Texture) -> &[ImageMip] {
    &texture.mips
}

/// Mutable additional mip levels (`level >= 1`) of `texture`.
pub fn texture_mips_mut(texture: &mut Texture) -> &mut Vec<ImageMip> {
    &mut texture.mips
}

/// Total pixel count of mip 0.
pub fn texture_pixel_count(texture: &Texture) -> usize {
    texture.pixel_count()
}

/// Expected byte length of mip 0 for `texture`'s format and extent.
pub fn texture_expected_data_len(texture: &Texture) -> usize {
    texture.expected_data_len()
}

/// Extent of mip `level`, or `None` if `level >= texture.mip_level_count()`.
pub fn texture_mip_extent(texture: &Texture, level: u32) -> Option<(u32, u32)> {
    texture.mip_extent(level)
}

/// Borrowed view of mip `level`, or `None` if `level >= texture.mip_level_count()`.
pub fn texture_mip_level(texture: &Texture, level: u32) -> Option<ImageMipView<'_>> {
    texture.mip_level(level)
}

/// Whether `texture` has non-zero extent and complete byte payloads for all mip levels.
pub fn texture_is_data_complete(texture: &Texture) -> bool {
    texture.is_data_complete()
}
