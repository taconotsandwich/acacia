pub mod camera2d;
mod component_probe;
pub mod overlays;
pub mod parallax_layer;
mod registration;
pub mod sorting_group;
pub mod sprite;
pub mod sprite_mask;
pub mod sprite_renderer;

pub use registration::register;

use camera2d::{
    acacia_camera2d_fit_zoom, acacia_camera2d_get, acacia_camera2d_last_error, acacia_camera2d_screen_to_world,
    acacia_camera2d_set, acacia_camera2d_world_to_screen, acacia_pixels_per_unit_get,
};
use parallax_layer::{
    acacia_parallax_layer_get, acacia_parallax_layer_get_clock, acacia_parallax_layer_last_error,
    acacia_parallax_layer_set, acacia_parallax_layer_set_clock,
};
use sorting_group::{
    acacia_sorting_group_get_sort_layer, acacia_sorting_group_get_sort_order, acacia_sorting_group_set_sort_layer,
    acacia_sorting_group_set_sort_order,
};
use sprite::{
    acacia_sprite_atlas_id, acacia_sprite_border, acacia_sprite_filter, acacia_sprite_pivot,
    acacia_sprite_pixels_per_unit, acacia_sprite_premultiplied, acacia_sprite_rect, acacia_sprite_trim_rect,
    acacia_sprite_wrap, acacia_texture_atlas_filter_mode, acacia_texture_atlas_height, acacia_texture_atlas_image_id,
    acacia_texture_atlas_sprite_count, acacia_texture_atlas_sprite_id_at, acacia_texture_atlas_sprite_id_for_name,
    acacia_texture_atlas_sprite_name_at, acacia_texture_atlas_width,
};
use sprite_mask::{
    acacia_sprite_mask_get_alpha_cutoff, acacia_sprite_mask_get_back_sort_layer,
    acacia_sprite_mask_get_back_sort_order, acacia_sprite_mask_get_front_sort_layer,
    acacia_sprite_mask_get_front_sort_order, acacia_sprite_mask_get_is_custom_range_active,
    acacia_sprite_mask_get_sprite, acacia_sprite_mask_last_error, acacia_sprite_mask_set_alpha_cutoff,
    acacia_sprite_mask_set_back_sort_layer, acacia_sprite_mask_set_back_sort_order,
    acacia_sprite_mask_set_front_sort_layer, acacia_sprite_mask_set_front_sort_order,
    acacia_sprite_mask_set_is_custom_range_active, acacia_sprite_mask_set_sprite,
};
use sprite_renderer::{
    acacia_sprite_renderer_get_color, acacia_sprite_renderer_get_draw_mode, acacia_sprite_renderer_get_fill,
    acacia_sprite_renderer_get_filter_mode, acacia_sprite_renderer_get_flip_x, acacia_sprite_renderer_get_flip_y,
    acacia_sprite_renderer_get_mask_interaction, acacia_sprite_renderer_get_material,
    acacia_sprite_renderer_get_pivot_mode, acacia_sprite_renderer_get_size, acacia_sprite_renderer_get_sort_layer,
    acacia_sprite_renderer_get_sort_order, acacia_sprite_renderer_get_sprite, acacia_sprite_renderer_get_visible,
    acacia_sprite_renderer_last_error, acacia_sprite_renderer_set_color, acacia_sprite_renderer_set_draw_mode,
    acacia_sprite_renderer_set_fill, acacia_sprite_renderer_set_filter_mode, acacia_sprite_renderer_set_flip_x,
    acacia_sprite_renderer_set_flip_y, acacia_sprite_renderer_set_mask_interaction,
    acacia_sprite_renderer_set_material, acacia_sprite_renderer_set_pivot_mode, acacia_sprite_renderer_set_size,
    acacia_sprite_renderer_set_sort_layer, acacia_sprite_renderer_set_sort_order, acacia_sprite_renderer_set_sprite,
    acacia_sprite_renderer_set_visible,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-rendering2d-ffi",
    exports: [
        acacia_camera2d_get,
        acacia_camera2d_set,
        acacia_camera2d_screen_to_world,
        acacia_camera2d_world_to_screen,
        acacia_camera2d_fit_zoom,
        acacia_camera2d_last_error,
        acacia_pixels_per_unit_get,
        acacia_parallax_layer_get,
        acacia_parallax_layer_set,
        acacia_parallax_layer_get_clock,
        acacia_parallax_layer_set_clock,
        acacia_parallax_layer_last_error,
        acacia_sorting_group_get_sort_layer,
        acacia_sorting_group_set_sort_layer,
        acacia_sorting_group_get_sort_order,
        acacia_sorting_group_set_sort_order,
        acacia_texture_atlas_sprite_count,
        acacia_texture_atlas_sprite_name_at,
        acacia_texture_atlas_sprite_id_at,
        acacia_texture_atlas_sprite_id_for_name,
        acacia_texture_atlas_image_id,
        acacia_texture_atlas_width,
        acacia_texture_atlas_height,
        acacia_texture_atlas_filter_mode,
        acacia_sprite_atlas_id,
        acacia_sprite_pixels_per_unit,
        acacia_sprite_rect,
        acacia_sprite_trim_rect,
        acacia_sprite_pivot,
        acacia_sprite_border,
        acacia_sprite_premultiplied,
        acacia_sprite_filter,
        acacia_sprite_wrap,
        acacia_sprite_mask_get_sprite,
        acacia_sprite_mask_set_sprite,
        acacia_sprite_mask_get_alpha_cutoff,
        acacia_sprite_mask_set_alpha_cutoff,
        acacia_sprite_mask_get_is_custom_range_active,
        acacia_sprite_mask_set_is_custom_range_active,
        acacia_sprite_mask_get_front_sort_layer,
        acacia_sprite_mask_set_front_sort_layer,
        acacia_sprite_mask_get_front_sort_order,
        acacia_sprite_mask_set_front_sort_order,
        acacia_sprite_mask_get_back_sort_layer,
        acacia_sprite_mask_set_back_sort_layer,
        acacia_sprite_mask_get_back_sort_order,
        acacia_sprite_mask_set_back_sort_order,
        acacia_sprite_mask_last_error,
        acacia_sprite_renderer_get_color,
        acacia_sprite_renderer_get_draw_mode,
        acacia_sprite_renderer_get_fill,
        acacia_sprite_renderer_get_filter_mode,
        acacia_sprite_renderer_get_flip_x,
        acacia_sprite_renderer_get_flip_y,
        acacia_sprite_renderer_get_mask_interaction,
        acacia_sprite_renderer_get_material,
        acacia_sprite_renderer_get_pivot_mode,
        acacia_sprite_renderer_get_size,
        acacia_sprite_renderer_get_sort_layer,
        acacia_sprite_renderer_get_sort_order,
        acacia_sprite_renderer_get_sprite,
        acacia_sprite_renderer_get_visible,
        acacia_sprite_renderer_last_error,
        acacia_sprite_renderer_set_color,
        acacia_sprite_renderer_set_draw_mode,
        acacia_sprite_renderer_set_fill,
        acacia_sprite_renderer_set_filter_mode,
        acacia_sprite_renderer_set_flip_x,
        acacia_sprite_renderer_set_flip_y,
        acacia_sprite_renderer_set_mask_interaction,
        acacia_sprite_renderer_set_material,
        acacia_sprite_renderer_set_pivot_mode,
        acacia_sprite_renderer_set_size,
        acacia_sprite_renderer_set_sort_layer,
        acacia_sprite_renderer_set_sort_order,
        acacia_sprite_renderer_set_sprite,
        acacia_sprite_renderer_set_visible,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

pub mod types;
