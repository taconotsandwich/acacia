use acacia_editor_host::thumbnails::ThumbnailCache;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub(crate) fn create_thumbnail_cache() -> ThumbnailCache<Image> {
    ThumbnailCache::new(image_from_rgba)
}

fn image_from_rgba(pixels: image::RgbaImage) -> Image {
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        pixels.as_raw(),
        pixels.width(),
        pixels.height(),
    );
    Image::from_rgba8(buffer)
}
