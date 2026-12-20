pub mod gpu_resources;
pub mod graphics;
mod loaded_asset;
pub mod particle_system;
#[cfg(feature = "particle-test-support")]
pub mod particle_system_testkit;
mod registration;
pub mod render_pipeline;
pub mod render_zones;
pub mod screen_capture;
pub mod text_renderer;
pub mod texture;

use graphics::acacia_graphics_snapshot;
pub use registration::register;
use render_pipeline::{
    acacia_render_pipeline_apply_config, acacia_render_pipeline_frame_execute_passes,
    acacia_render_pipeline_frame_render_camera, acacia_render_pipeline_frame_render_cameras,
    acacia_render_pipeline_get_quality_level, acacia_render_pipeline_set_quality_level,
    acacia_render_pipeline_submit_script_feature_passes, acacia_renderer_get_feature_count,
    acacia_renderer_get_feature_enabled, acacia_renderer_get_feature_id, acacia_renderer_get_feature_name,
    acacia_renderer_get_setting_info, acacia_renderer_insert_feature, acacia_renderer_move_feature,
    acacia_renderer_remove_feature, acacia_renderer_set_feature_enabled, acacia_renderer_set_feature_setting,
};
use render_zones::acacia_render_zones_get;
use screen_capture::{
    acacia_screen_capture_get_data, acacia_screen_capture_poll, acacia_screen_capture_release,
    acacia_screen_capture_request, acacia_screen_capture_size,
};
pub use text_renderer::{
    FfiTextRenderer, acacia_text_renderer_add, acacia_text_renderer_get, acacia_text_renderer_remove,
    acacia_text_renderer_set, acacia_text_renderer_text_read, acacia_text_renderer_text_set,
};
use texture::{
    acacia_graphics_blit, acacia_render_texture_create, acacia_render_texture_destroy,
    acacia_render_texture_get_height, acacia_render_texture_get_width, acacia_runtime_texture_apply,
    acacia_runtime_texture_create, acacia_runtime_texture_create_from_image, acacia_runtime_texture_destroy,
    acacia_runtime_texture_get_height, acacia_runtime_texture_get_pixel, acacia_runtime_texture_get_pixels,
    acacia_runtime_texture_get_width, acacia_runtime_texture_set_filter_mode, acacia_runtime_texture_set_pixel,
    acacia_runtime_texture_set_pixels, acacia_runtime_texture_set_wrap_mode,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-rendering-ffi",
    exports: [
        acacia_graphics_snapshot,
        acacia_screen_capture_request,
        acacia_screen_capture_poll,
        acacia_screen_capture_size,
        acacia_screen_capture_get_data,
        acacia_screen_capture_release,
        acacia_runtime_texture_create,
        acacia_runtime_texture_create_from_image,
        acacia_runtime_texture_destroy,
        acacia_runtime_texture_set_pixel,
        acacia_runtime_texture_get_pixel,
        acacia_runtime_texture_set_pixels,
        acacia_runtime_texture_get_pixels,
        acacia_runtime_texture_apply,
        acacia_runtime_texture_get_width,
        acacia_runtime_texture_get_height,
        acacia_runtime_texture_set_filter_mode,
        acacia_runtime_texture_set_wrap_mode,
        acacia_render_texture_create,
        acacia_render_texture_destroy,
        acacia_render_texture_get_width,
        acacia_render_texture_get_height,
        acacia_graphics_blit,
        acacia_renderer_get_feature_count,
        acacia_renderer_get_feature_id,
        acacia_renderer_get_feature_name,
        acacia_renderer_get_feature_enabled,
        acacia_renderer_set_feature_enabled,
        acacia_renderer_set_feature_setting,
        acacia_renderer_insert_feature,
        acacia_renderer_remove_feature,
        acacia_renderer_move_feature,
        acacia_renderer_get_setting_info,
        acacia_render_pipeline_apply_config,
        acacia_render_pipeline_get_quality_level,
        acacia_render_pipeline_set_quality_level,
        acacia_render_pipeline_submit_script_feature_passes,
        acacia_render_pipeline_frame_render_cameras,
        acacia_render_pipeline_frame_render_camera,
        acacia_render_pipeline_frame_execute_passes,
        acacia_render_zones_get,
        acacia_text_renderer_add,
        acacia_text_renderer_get,
        acacia_text_renderer_remove,
        acacia_text_renderer_set,
        acacia_text_renderer_text_read,
        acacia_text_renderer_text_set,
    ],
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;
