mod gpu_resources;

mod lifecycle;
pub use lifecycle::{acacia_texture2d_apply, acacia_texture2d_create, acacia_texture2d_destroy};

mod image;
pub use image::acacia_texture2d_create_from_image;

mod pixels;
pub use pixels::{
    acacia_texture2d_get_pixel, acacia_texture2d_get_pixels, acacia_texture2d_set_pixel,
    acacia_texture2d_set_pixels,
};

mod properties;
pub use properties::{
    acacia_texture2d_get_height, acacia_texture2d_get_width, acacia_texture2d_set_filter_mode,
    acacia_texture2d_set_wrap_mode,
};

mod render_texture;
pub use render_texture::{
    acacia_render_texture_create, acacia_render_texture_destroy, acacia_render_texture_get_height,
    acacia_render_texture_get_width,
};

mod graphics;
pub use graphics::acacia_graphics_blit;
