use acacia_gpu::{RuntimeTextureError, RuntimeTextureRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::ffi::access::{read_world, write_world};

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

/// Read the bound world's runtime textures, or `None` without a world.
fn read_textures<T>(
    read: impl FnOnce(&RuntimeTextureRegistry) -> Result<T, RuntimeTextureError>,
) -> Option<Result<T, RuntimeTextureError>> {
    read_world(|world| {
        let textures = world.get_resource::<RuntimeTextureRegistry>().ok_or(MISSING_TEXTURES)?;
        read(&textures)
    })
}

/// Change the bound world's runtime textures, or `None` without a world.
fn write_textures<T>(
    write: impl FnOnce(&mut RuntimeTextureRegistry) -> Result<T, RuntimeTextureError>,
) -> Option<Result<T, RuntimeTextureError>> {
    write_world(|world| {
        let mut textures = world
            .get_resource_mut::<RuntimeTextureRegistry>()
            .ok_or(MISSING_TEXTURES)?;
        write(&mut textures)
    })
}

const MISSING_TEXTURES: RuntimeTextureError = RuntimeTextureError::MissingResource("RuntimeTextureRegistry");

/// The handle `bits` names: one that names no entry when they are no handle.
fn live_handle<T>(bits: u64) -> Handle<T> {
    Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER)
}

/// The limits a script's texture size is checked against: the world's GPU
/// device's, or the RHI defaults every device holds without one.
fn texture_limits(world: &acacia_ecs::World) -> acacia_rhi::GraphicsLimits {
    world
        .get_resource::<acacia_gpu::GpuDevice>()
        .map_or_else(acacia_rhi::GraphicsLimits::default, |gpu| gpu.limits().clone())
}
