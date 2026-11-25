mod camera2d;
mod component_probe;
mod registration;
mod render_pipeline;
pub mod sprite;

pub use registration::register;

use sprite::{
    acacia_render2d_atlas_id, acacia_render2d_pixels_per_unit, acacia_texture_atlas_image_id,
    acacia_texture_atlas_sprite_count, acacia_texture_atlas_sprite_id_at,
    acacia_texture_atlas_sprite_id_for_name, acacia_texture_atlas_sprite_name_at,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-rendering2d-ffi",
    exports: [
        acacia_texture_atlas_sprite_count,
        acacia_texture_atlas_sprite_name_at,
        acacia_texture_atlas_sprite_id_at,
        acacia_texture_atlas_sprite_id_for_name,
        acacia_texture_atlas_image_id,
        acacia_render2d_atlas_id,
        acacia_render2d_pixels_per_unit,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;
