//! GPU pixel formats an image asset can be stored in, and the block math
//! that turns a mip extent into a byte count.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    Rgba8,
    Bc7,
    Astc4x4,
    Etc2,
}

impl ImageFormat {
    pub const fn stable_id(self) -> u32 {
        match self {
            ImageFormat::Rgba8 => 0,
            ImageFormat::Bc7 => 1,
            ImageFormat::Astc4x4 => 2,
            ImageFormat::Etc2 => 3,
        }
    }

    pub fn from_stable_id(id: u32) -> Option<Self> {
        match id {
            0 => Some(ImageFormat::Rgba8),
            1 => Some(ImageFormat::Bc7),
            2 => Some(ImageFormat::Astc4x4),
            3 => Some(ImageFormat::Etc2),
            _ => None,
        }
    }

    pub fn block_dimensions(self) -> (u32, u32) {
        match self {
            ImageFormat::Rgba8 => (1, 1),
            ImageFormat::Bc7 | ImageFormat::Astc4x4 | ImageFormat::Etc2 => (4, 4),
        }
    }

    pub fn bytes_per_block(self) -> usize {
        match self {
            ImageFormat::Rgba8 => 4,
            ImageFormat::Bc7 | ImageFormat::Astc4x4 | ImageFormat::Etc2 => 16,
        }
    }

    pub fn blocks_for_extent(self, width: u32, height: u32) -> (u32, u32) {
        let (block_width, block_height) = self.block_dimensions();
        (
            width.max(1).div_ceil(block_width),
            height.max(1).div_ceil(block_height),
        )
    }

    pub fn bytes_per_row(self, width: u32) -> u32 {
        let (blocks_wide, _) = self.blocks_for_extent(width, 1);
        blocks_wide * self.bytes_per_block() as u32
    }

    pub fn rows_per_image(self, height: u32) -> u32 {
        let (_, blocks_high) = self.blocks_for_extent(1, height);
        blocks_high
    }

    pub fn data_len_for_extent(self, width: u32, height: u32) -> usize {
        let (blocks_wide, blocks_high) = self.blocks_for_extent(width, height);
        blocks_wide as usize * blocks_high as usize * self.bytes_per_block()
    }

    /// The block-aligned (physical) extent for a copy/upload of a mip whose
    /// logical size is `width` x `height`. Block-compressed mips smaller than a
    /// block — e.g. the 2x2 and 1x1 levels of a 32x32 BC7 chain — are stored as
    /// one full block, and `wgpu::Queue::write_texture` requires the copy extent
    /// to be block-aligned rather than the logical mip size. For uncompressed
    /// formats (1x1 blocks) this returns the extent unchanged.
    pub fn physical_extent(self, width: u32, height: u32) -> (u32, u32) {
        let (blocks_wide, blocks_high) = self.blocks_for_extent(width, height);
        let (block_width, block_height) = self.block_dimensions();
        (blocks_wide * block_width, blocks_high * block_height)
    }
}
