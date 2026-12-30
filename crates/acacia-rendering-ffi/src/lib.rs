#[cfg(feature = "post")]
pub mod anti_aliasing;
pub mod camera_overrides;
pub mod color_vision;
pub mod gpu_resources;
pub mod graphics;
pub mod graphics_options;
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

#[cfg(feature = "post")]
use anti_aliasing::{acacia_anti_aliasing_get_mode, acacia_anti_aliasing_set_mode};
use camera_overrides::{
    acacia_camera_render_overrides_add, acacia_camera_render_overrides_clear_all,
    acacia_camera_render_overrides_clear_feature_enabled, acacia_camera_render_overrides_clear_feature_setting,
    acacia_camera_render_overrides_get_feature_enabled, acacia_camera_render_overrides_get_feature_setting,
    acacia_camera_render_overrides_is_empty, acacia_camera_render_overrides_remove,
    acacia_camera_render_overrides_set_feature_enabled, acacia_camera_render_overrides_set_feature_setting,
};
use color_vision::{
    acacia_color_vision_get_deficiency, acacia_color_vision_get_mode, acacia_color_vision_get_strength,
    acacia_color_vision_set_deficiency, acacia_color_vision_set_mode, acacia_color_vision_set_strength,
};
use graphics::acacia_graphics_snapshot;
use graphics_options::{
    acacia_graphics_get_active_msaa_sample_count, acacia_graphics_get_brightness, acacia_graphics_get_device_limits,
    acacia_graphics_get_msaa_sample_count, acacia_graphics_get_quality_level, acacia_graphics_get_render_scale,
    acacia_graphics_set_brightness, acacia_graphics_set_msaa_sample_count, acacia_graphics_set_quality_level,
    acacia_graphics_set_render_scale, acacia_screen_size_get,
};
pub use registration::register;
use render_pipeline::{
    acacia_compute_pass_abort, acacia_compute_pass_allow_pass_culling, acacia_compute_pass_begin,
    acacia_compute_pass_dispatch, acacia_compute_pass_end, acacia_compute_pass_read_buffer,
    acacia_compute_pass_read_texture, acacia_compute_pass_set_global_float, acacia_compute_pass_set_global_matrix,
    acacia_compute_pass_set_global_texture, acacia_compute_pass_set_global_vector, acacia_compute_pass_set_keyword,
    acacia_compute_pass_write_buffer, acacia_compute_pass_write_texture, acacia_raster_pass_abort,
    acacia_raster_pass_allow_pass_culling, acacia_raster_pass_begin, acacia_raster_pass_blit, acacia_raster_pass_blur,
    acacia_raster_pass_clear, acacia_raster_pass_draw_mesh, acacia_raster_pass_draw_renderer_list,
    acacia_raster_pass_end, acacia_raster_pass_read_buffer, acacia_raster_pass_read_depth,
    acacia_raster_pass_read_texture, acacia_raster_pass_set_global_float, acacia_raster_pass_set_global_matrix,
    acacia_raster_pass_set_global_texture, acacia_raster_pass_set_global_vector, acacia_raster_pass_set_keyword,
    acacia_raster_pass_write_buffer, acacia_raster_pass_write_color, acacia_raster_pass_write_color_cleared,
    acacia_raster_pass_write_depth, acacia_raster_pass_write_depth_cleared, acacia_render_feature_register,
    acacia_render_graph_camera_color, acacia_render_graph_camera_depth, acacia_render_graph_camera_ldr,
    acacia_render_graph_context_get_camera, acacia_render_graph_context_get_info,
    acacia_render_graph_context_get_matrices, acacia_render_graph_create_buffer, acacia_render_graph_create_texture,
    acacia_render_graph_frame_output, acacia_render_graph_import_buffer, acacia_render_graph_import_texture,
    acacia_render_graph_keep_history, acacia_render_graph_last_error_code, acacia_render_graph_publish_scene_color,
    acacia_render_graph_read_history, acacia_render_graph_texture, acacia_render_pipeline_apply_config,
    acacia_render_pipeline_event_get_camera, acacia_render_pipeline_events_set_callback,
    acacia_render_pipeline_frame_abort_graph, acacia_render_pipeline_frame_begin_graph,
    acacia_render_pipeline_frame_cull, acacia_render_pipeline_frame_execute_graph,
    acacia_render_pipeline_frame_render_camera, acacia_render_pipeline_frame_render_cameras,
    acacia_renderer_get_feature_count, acacia_renderer_get_feature_enabled, acacia_renderer_get_feature_id,
    acacia_renderer_get_feature_name, acacia_renderer_get_setting_info, acacia_renderer_insert_feature,
    acacia_renderer_move_feature, acacia_renderer_remove_feature, acacia_renderer_set_feature_enabled,
    acacia_renderer_set_feature_setting,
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
        acacia_graphics_get_render_scale,
        acacia_graphics_set_render_scale,
        acacia_graphics_get_msaa_sample_count,
        acacia_graphics_set_msaa_sample_count,
        acacia_graphics_get_active_msaa_sample_count,
        acacia_graphics_get_device_limits,
        acacia_graphics_get_brightness,
        acacia_graphics_set_brightness,
        acacia_graphics_get_quality_level,
        acacia_graphics_set_quality_level,
        acacia_screen_size_get,
        #[cfg(feature = "post")]
        acacia_anti_aliasing_get_mode,
        #[cfg(feature = "post")]
        acacia_anti_aliasing_set_mode,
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
        acacia_color_vision_get_deficiency,
        acacia_color_vision_set_deficiency,
        acacia_color_vision_get_mode,
        acacia_color_vision_set_mode,
        acacia_color_vision_get_strength,
        acacia_color_vision_set_strength,
        acacia_render_feature_register,
        acacia_render_pipeline_frame_render_cameras,
        acacia_render_pipeline_frame_render_camera,
        acacia_render_pipeline_frame_begin_graph,
        acacia_render_pipeline_frame_execute_graph,
        acacia_render_pipeline_frame_abort_graph,
        acacia_render_pipeline_frame_cull,
        acacia_render_pipeline_events_set_callback,
        acacia_render_pipeline_event_get_camera,
        acacia_render_graph_last_error_code,
        acacia_render_graph_camera_color,
        acacia_render_graph_camera_depth,
        acacia_render_graph_camera_ldr,
        acacia_render_graph_frame_output,
        acacia_render_graph_texture,
        acacia_render_graph_create_texture,
        acacia_render_graph_create_buffer,
        acacia_render_graph_import_texture,
        acacia_render_graph_import_buffer,
        acacia_render_graph_read_history,
        acacia_render_graph_keep_history,
        acacia_render_graph_publish_scene_color,
        acacia_render_graph_context_get_info,
        acacia_render_graph_context_get_matrices,
        acacia_render_graph_context_get_camera,
        acacia_raster_pass_begin,
        acacia_raster_pass_end,
        acacia_raster_pass_abort,
        acacia_raster_pass_read_texture,
        acacia_raster_pass_write_color,
        acacia_raster_pass_write_color_cleared,
        acacia_raster_pass_read_depth,
        acacia_raster_pass_write_depth,
        acacia_raster_pass_write_depth_cleared,
        acacia_raster_pass_read_buffer,
        acacia_raster_pass_write_buffer,
        acacia_raster_pass_set_global_float,
        acacia_raster_pass_set_global_vector,
        acacia_raster_pass_set_global_matrix,
        acacia_raster_pass_set_global_texture,
        acacia_raster_pass_set_keyword,
        acacia_raster_pass_allow_pass_culling,
        acacia_raster_pass_clear,
        acacia_raster_pass_blit,
        acacia_raster_pass_blur,
        acacia_raster_pass_draw_renderer_list,
        acacia_raster_pass_draw_mesh,
        acacia_compute_pass_begin,
        acacia_compute_pass_end,
        acacia_compute_pass_abort,
        acacia_compute_pass_read_texture,
        acacia_compute_pass_write_texture,
        acacia_compute_pass_read_buffer,
        acacia_compute_pass_write_buffer,
        acacia_compute_pass_set_global_float,
        acacia_compute_pass_set_global_vector,
        acacia_compute_pass_set_global_matrix,
        acacia_compute_pass_set_global_texture,
        acacia_compute_pass_set_keyword,
        acacia_compute_pass_allow_pass_culling,
        acacia_compute_pass_dispatch,
        acacia_render_zones_get,
        acacia_camera_render_overrides_add,
        acacia_camera_render_overrides_remove,
        acacia_camera_render_overrides_is_empty,
        acacia_camera_render_overrides_get_feature_enabled,
        acacia_camera_render_overrides_set_feature_enabled,
        acacia_camera_render_overrides_clear_feature_enabled,
        acacia_camera_render_overrides_get_feature_setting,
        acacia_camera_render_overrides_set_feature_setting,
        acacia_camera_render_overrides_clear_feature_setting,
        acacia_camera_render_overrides_clear_all,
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
