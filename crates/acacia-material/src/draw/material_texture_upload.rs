use acacia_core::TextureColorSpace;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_image::Texture;

/// Upload a complete image asset in its intended sampling color space.
pub fn upload_image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
    color_space: TextureColorSpace,
) -> Option<GpuTextureId> {
    acacia_render::texture_upload::upload_image_texture(gpu, textures, image, color_space, "material_texture")
}
