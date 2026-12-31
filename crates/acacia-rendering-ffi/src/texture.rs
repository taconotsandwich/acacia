mod lifecycle;
pub use lifecycle::{acacia_runtime_texture_apply, acacia_runtime_texture_create, acacia_runtime_texture_destroy};

mod image;
pub use image::acacia_runtime_texture_create_from_image;

mod pixels;
pub use pixels::{
    acacia_runtime_texture_get_pixel, acacia_runtime_texture_get_pixels, acacia_runtime_texture_set_pixel,
    acacia_runtime_texture_set_pixels,
};

mod properties;
pub use properties::{
    acacia_runtime_texture_get_height, acacia_runtime_texture_get_width, acacia_runtime_texture_set_filter_mode,
    acacia_runtime_texture_set_wrap_mode,
};

mod runtime_render_texture;
pub use runtime_render_texture::{
    acacia_runtime_render_texture_create, acacia_runtime_render_texture_destroy,
    acacia_runtime_render_texture_get_height, acacia_runtime_render_texture_get_width,
};

mod graphics;
pub use graphics::acacia_graphics_blit;

/// The limits a script's texture size is checked against: the world's GPU
/// device's, or the RHI defaults every device holds without one.
fn texture_limits(world: &acacia_ecs::World) -> acacia_rhi::GraphicsLimits {
    world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map_or_else(acacia_rhi::GraphicsLimits::default, |gpu| gpu.limits().clone())
}
