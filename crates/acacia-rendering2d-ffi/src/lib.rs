pub mod camera2d;
mod component_probe;
pub mod overlays;
mod registration;
mod render_pipeline;
pub mod sprite;
pub mod sprite_renderer;

pub use registration::register;

use camera2d::{
    acacia_camera2d_fit_zoom, acacia_camera2d_get, acacia_camera2d_screen_to_world,
    acacia_camera2d_set, acacia_camera2d_world_to_screen,
};
use sprite::{
    acacia_render2d_atlas_id, acacia_render2d_pixels_per_unit, acacia_texture_atlas_image_id,
    acacia_texture_atlas_sprite_count, acacia_texture_atlas_sprite_id_at,
    acacia_texture_atlas_sprite_id_for_name, acacia_texture_atlas_sprite_name_at,
};
use sprite_renderer::{
    acacia_render2d_sprite_renderer_add, acacia_render2d_sprite_renderer_get_color,
    acacia_render2d_sprite_renderer_get_fill, acacia_render2d_sprite_renderer_get_flip_x,
    acacia_render2d_sprite_renderer_get_flip_y, acacia_render2d_sprite_renderer_get_sorting_order,
    acacia_render2d_sprite_renderer_get_sprite, acacia_render2d_sprite_renderer_get_visible,
    acacia_render2d_sprite_renderer_remove, acacia_render2d_sprite_renderer_set_color,
    acacia_render2d_sprite_renderer_set_fill, acacia_render2d_sprite_renderer_set_flip_x,
    acacia_render2d_sprite_renderer_set_flip_y, acacia_render2d_sprite_renderer_set_sorting_order,
    acacia_render2d_sprite_renderer_set_sprite, acacia_render2d_sprite_renderer_set_visible,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-rendering2d-ffi",
    exports: [
        acacia_camera2d_get,
        acacia_camera2d_set,
        acacia_camera2d_screen_to_world,
        acacia_camera2d_world_to_screen,
        acacia_camera2d_fit_zoom,
        acacia_texture_atlas_sprite_count,
        acacia_texture_atlas_sprite_name_at,
        acacia_texture_atlas_sprite_id_at,
        acacia_texture_atlas_sprite_id_for_name,
        acacia_texture_atlas_image_id,
        acacia_render2d_atlas_id,
        acacia_render2d_pixels_per_unit,
        acacia_render2d_sprite_renderer_add,
        acacia_render2d_sprite_renderer_remove,
        acacia_render2d_sprite_renderer_get_color,
        acacia_render2d_sprite_renderer_get_fill,
        acacia_render2d_sprite_renderer_get_flip_x,
        acacia_render2d_sprite_renderer_get_flip_y,
        acacia_render2d_sprite_renderer_get_sorting_order,
        acacia_render2d_sprite_renderer_get_sprite,
        acacia_render2d_sprite_renderer_get_visible,
        acacia_render2d_sprite_renderer_set_flip_x,
        acacia_render2d_sprite_renderer_set_color,
        acacia_render2d_sprite_renderer_set_fill,
        acacia_render2d_sprite_renderer_set_flip_y,
        acacia_render2d_sprite_renderer_set_sorting_order,
        acacia_render2d_sprite_renderer_set_sprite,
        acacia_render2d_sprite_renderer_set_visible,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

pub mod types;
