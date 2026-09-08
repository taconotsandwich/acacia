use std::fmt;

use ash::vk;

/// How decoded-picture-buffer slots are backed by Vulkan images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DpbLayout {
    /// Each slot owns an independent single-layer image.
    SeparateImages,
    /// Every slot is one layer of a shared image array.
    LayeredImage,
}

impl DpbLayout {
    pub(crate) fn from_capabilities(flags: vk::VideoCapabilityFlagsKHR) -> Self {
        if flags.contains(vk::VideoCapabilityFlagsKHR::SEPARATE_REFERENCE_IMAGES) {
            Self::SeparateImages
        } else {
            Self::LayeredImage
        }
    }
}

impl fmt::Display for DpbLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SeparateImages => formatter.write_str("separate images (one image per slot)"),
            Self::LayeredImage => formatter.write_str("layered image (one array layer per slot)"),
        }
    }
}
