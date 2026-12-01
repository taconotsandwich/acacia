use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};

/// Texture layout behind every shared Play-mode frame-ring slot.
pub(crate) fn slot_descriptor(size: Extent3d, format: TextureFormat, usage: TextureUsages) -> TextureDescriptor {
    TextureDescriptor::new(size, TextureDimension::D2, format, usage).with_label("play frame slot")
}
