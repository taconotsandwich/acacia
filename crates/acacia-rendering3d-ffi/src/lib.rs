pub mod camera;
pub mod commands;
mod component_probe;
pub mod light;
pub mod line_renderer;
mod loaded_assets;
pub mod material;
pub mod mesh;
pub mod mesh_renderer;
pub mod overlays;
mod registration;
#[cfg(test)]
#[path = "tests/render_pipeline/mod.rs"]
mod render_pipeline_tests;
pub mod shadows;
#[cfg(feature = "test-fixtures")]
mod tween_test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use tween_test_fixtures::{
    acacia_test_tween_material_change, acacia_test_tween_material_install, acacia_test_tween_material_override_present,
    acacia_test_tween_material_property_key,
};
pub mod trail_renderer;
use camera::{
    acacia_camera3d_add_overlay, acacia_camera3d_clear_overlays, acacia_camera3d_cut, acacia_camera3d_get,
    acacia_camera3d_get_convergence, acacia_camera3d_get_culling_mask, acacia_camera3d_get_exposure_ev100,
    acacia_camera3d_get_main, acacia_camera3d_get_overlay, acacia_camera3d_get_overlay_count,
    acacia_camera3d_remove_overlay, acacia_camera3d_screen_point_to_ray, acacia_camera3d_screen_to_world,
    acacia_camera3d_set, acacia_camera3d_set_culling_mask, acacia_camera3d_world_to_screen,
};
use light::{
    acacia_directional_light3d_get, acacia_directional_light3d_set, acacia_disc_light_get,
    acacia_disc_light_get_luminance, acacia_disc_light_get_range, acacia_disc_light_set, acacia_light3d_last_error,
    acacia_lightmap_data_values, acacia_point_light3d_get, acacia_point_light3d_set, acacia_probe_volume_data_values,
    acacia_probe_volume_get, acacia_probe_volume_set, acacia_rect_light_get, acacia_rect_light_get_luminance,
    acacia_rect_light_get_range, acacia_rect_light_set, acacia_reflection_probe_data_values,
    acacia_reflection_probe_get, acacia_reflection_probe_request_capture, acacia_reflection_probe_set,
    acacia_spot_light3d_get, acacia_spot_light3d_set,
};
use line_renderer::{
    acacia_line_renderer_get_position, acacia_line_renderer_set_alignment, acacia_line_renderer_set_corner_vertices,
    acacia_line_renderer_set_end_cap_vertices, acacia_line_renderer_set_end_color, acacia_line_renderer_set_end_width,
    acacia_line_renderer_set_point_count, acacia_line_renderer_set_position, acacia_line_renderer_set_positions,
    acacia_line_renderer_set_start_color, acacia_line_renderer_set_start_width, acacia_line_renderer_set_texture_mode,
    acacia_line_renderer_set_use_world_space,
};
use material::{
    acacia_material_create_lit, acacia_material_create_pbr, acacia_material_create_stylized,
    acacia_material_create_unlit, acacia_material_destroy, acacia_material_exists, acacia_material_get_alpha_mode,
    acacia_material_get_base_runtime_texture, acacia_material_get_base_texture, acacia_material_get_color,
    acacia_material_get_offset, acacia_material_get_pbr_slot, acacia_material_get_pipeline_kind,
    acacia_material_get_shininess, acacia_material_get_stylized_color, acacia_material_get_stylized_double_sided,
    acacia_material_get_stylized_scalar, acacia_material_get_stylized_texture, acacia_material_get_tiling,
    acacia_material_set_alpha_mode, acacia_material_set_base_runtime_texture, acacia_material_set_base_texture,
    acacia_material_set_color, acacia_material_set_offset, acacia_material_set_pbr_slot, acacia_material_set_shininess,
    acacia_material_set_stylized_color, acacia_material_set_stylized_double_sided, acacia_material_set_stylized_scalar,
    acacia_material_set_stylized_texture, acacia_material_set_tiling, acacia_project_material_clear_overrides,
    acacia_project_material_get_texture, acacia_project_material_get_uniform, acacia_project_material_set_texture,
    acacia_project_material_set_uniform,
};
use mesh::{
    acacia_mesh_create_from_data, acacia_mesh_create_primitive, acacia_mesh_release, acacia_mesh_update_from_data,
};
use mesh_renderer::{
    acacia_billboard_renderer_get, acacia_billboard_renderer_set, acacia_decal_get, acacia_decal_set,
    acacia_mesh_filter_get, acacia_mesh_filter_set, acacia_mesh_renderer_get, acacia_mesh_renderer_set,
    acacia_mesh_renderer_set_color, acacia_skinned_mesh_renderer_get_skin_influence_count,
    acacia_skinned_mesh_renderer_get_skin_matrix_count, acacia_skinned_mesh_renderer_set_skin_influences,
    acacia_skinned_mesh_renderer_set_skin_matrices,
};
pub use registration::register;
use shadows::{
    acacia_shadows_get_atlas_size, acacia_shadows_get_cascade_count, acacia_shadows_get_filter,
    acacia_shadows_get_quality, acacia_shadows_set_atlas_size, acacia_shadows_set_cascade_count,
    acacia_shadows_set_filter, acacia_shadows_set_quality,
};
use trail_renderer::{
    acacia_trail_renderer_set_autodestruct, acacia_trail_renderer_set_emitting, acacia_trail_renderer_set_end_color,
    acacia_trail_renderer_set_end_width, acacia_trail_renderer_set_min_vertex_distance,
    acacia_trail_renderer_set_start_color, acacia_trail_renderer_set_start_width, acacia_trail_renderer_set_time,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "rendering3d",
    exports: [
        acacia_camera3d_get,
        acacia_camera3d_set,
        acacia_camera3d_get_main,
        acacia_camera3d_get_exposure_ev100,
        acacia_camera3d_get_culling_mask,
        acacia_camera3d_set_culling_mask,
        acacia_camera3d_get_convergence,
        acacia_camera3d_cut,
        acacia_camera3d_get_overlay_count,
        acacia_camera3d_get_overlay,
        acacia_camera3d_add_overlay,
        acacia_camera3d_remove_overlay,
        acacia_camera3d_clear_overlays,
        acacia_camera3d_world_to_screen,
        acacia_camera3d_screen_to_world,
        acacia_camera3d_screen_point_to_ray,
        acacia_directional_light3d_get,
        acacia_directional_light3d_set,
        acacia_point_light3d_get,
        acacia_point_light3d_set,
        acacia_spot_light3d_get,
        acacia_spot_light3d_set,
        acacia_rect_light_get,
        acacia_rect_light_set,
        acacia_rect_light_get_luminance,
        acacia_rect_light_get_range,
        acacia_disc_light_get,
        acacia_disc_light_set,
        acacia_disc_light_get_luminance,
        acacia_disc_light_get_range,
        acacia_shadows_get_quality,
        acacia_shadows_set_quality,
        acacia_shadows_get_atlas_size,
        acacia_shadows_set_atlas_size,
        acacia_shadows_get_cascade_count,
        acacia_shadows_set_cascade_count,
        acacia_shadows_get_filter,
        acacia_shadows_set_filter,
        acacia_light3d_last_error,
        acacia_lightmap_data_values,
        acacia_probe_volume_get,
        acacia_probe_volume_set,
        acacia_probe_volume_data_values,
        acacia_reflection_probe_get,
        acacia_reflection_probe_set,
        acacia_reflection_probe_request_capture,
        acacia_reflection_probe_data_values,
        acacia_line_renderer_get_position,
        acacia_line_renderer_set_alignment,
        acacia_line_renderer_set_corner_vertices,
        acacia_line_renderer_set_end_cap_vertices,
        acacia_line_renderer_set_end_color,
        acacia_line_renderer_set_end_width,
        acacia_line_renderer_set_point_count,
        acacia_line_renderer_set_position,
        acacia_line_renderer_set_positions,
        acacia_line_renderer_set_start_color,
        acacia_line_renderer_set_start_width,
        acacia_line_renderer_set_texture_mode,
        acacia_line_renderer_set_use_world_space,
        acacia_material_get_tiling,
        acacia_material_set_tiling,
        acacia_material_get_offset,
        acacia_material_set_offset,
        acacia_material_get_base_runtime_texture,
        acacia_material_set_base_runtime_texture,
        acacia_material_get_color,
        acacia_material_set_color,
        acacia_material_get_alpha_mode,
        acacia_material_set_alpha_mode,
        acacia_material_exists,
        acacia_material_get_pipeline_kind,
        acacia_material_destroy,
        acacia_material_create_unlit,
        acacia_material_create_lit,
        acacia_material_create_stylized,
        acacia_material_get_pbr_slot,
        acacia_material_set_pbr_slot,
        acacia_material_get_shininess,
        acacia_material_set_shininess,
        acacia_material_create_pbr,
        acacia_material_get_base_texture,
        acacia_material_set_base_texture,
        acacia_project_material_set_uniform,
        acacia_project_material_get_uniform,
        acacia_project_material_set_texture,
        acacia_project_material_get_texture,
        acacia_project_material_clear_overrides,
        acacia_material_get_stylized_texture,
        acacia_material_set_stylized_texture,
        acacia_material_get_stylized_color,
        acacia_material_set_stylized_color,
        acacia_material_get_stylized_scalar,
        acacia_material_set_stylized_scalar,
        acacia_material_get_stylized_double_sided,
        acacia_material_set_stylized_double_sided,
        acacia_mesh_create_from_data,
        acacia_mesh_update_from_data,
        acacia_mesh_release,
        acacia_mesh_create_primitive,
        acacia_billboard_renderer_get,
        acacia_billboard_renderer_set,
        acacia_decal_get,
        acacia_decal_set,
        acacia_mesh_filter_get,
        acacia_mesh_filter_set,
        acacia_mesh_renderer_get,
        acacia_mesh_renderer_set,
        acacia_mesh_renderer_set_color,
        acacia_skinned_mesh_renderer_set_skin_matrices,
        acacia_skinned_mesh_renderer_get_skin_matrix_count,
        acacia_skinned_mesh_renderer_set_skin_influences,
        acacia_skinned_mesh_renderer_get_skin_influence_count,
        acacia_trail_renderer_set_autodestruct,
        acacia_trail_renderer_set_emitting,
        acacia_trail_renderer_set_end_color,
        acacia_trail_renderer_set_end_width,
        acacia_trail_renderer_set_min_vertex_distance,
        acacia_trail_renderer_set_start_color,
        acacia_trail_renderer_set_start_width,
        acacia_trail_renderer_set_time,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_material_property_key,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_material_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_material_change,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_material_override_present,
    ],
}

#[cfg(test)]
#[path = "tests/component_enable.rs"]
mod component_enable_tests;

#[cfg(test)]
#[path = "tests/loaded_assets.rs"]
mod loaded_assets_tests;

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

#[cfg(test)]
#[path = "tests/gpu.rs"]
mod gpu_tests;

pub mod ffi_types {
    use acacia_scripting_core::FfiEntity;

    include!("ffi_types_rendering3d.rs");
}
