mod access;
mod component_probe;
mod outline;
mod points;
mod properties;
mod test_fixtures;
mod types;

pub use outline::{
    acacia_shape_outline_compute, acacia_shape_outline_evaluate, acacia_shape_outline_find_nearest,
    acacia_shape_outline_is_clockwise, acacia_shape_outline_split,
};
pub use points::{
    acacia_terrain2d_get_local_bounds, acacia_terrain2d_get_outline, acacia_terrain2d_get_point,
    acacia_terrain2d_get_point_count, acacia_terrain2d_get_points, acacia_terrain2d_insert_point,
    acacia_terrain2d_remove_point, acacia_terrain2d_set_point, acacia_terrain2d_set_points,
};
pub use properties::{
    acacia_terrain2d_get_collider_detail, acacia_terrain2d_get_collider_offset, acacia_terrain2d_get_color,
    acacia_terrain2d_get_corner_angle_threshold, acacia_terrain2d_get_fill_pixels_per_unit,
    acacia_terrain2d_get_is_open_ended, acacia_terrain2d_get_profile, acacia_terrain2d_get_sort_layer,
    acacia_terrain2d_get_sort_order, acacia_terrain2d_get_spline_detail, acacia_terrain2d_get_stretch_uv,
    acacia_terrain2d_get_update_collider, acacia_terrain2d_get_world_space_uv, acacia_terrain2d_set_collider_detail,
    acacia_terrain2d_set_collider_offset, acacia_terrain2d_set_color, acacia_terrain2d_set_corner_angle_threshold,
    acacia_terrain2d_set_fill_pixels_per_unit, acacia_terrain2d_set_is_open_ended, acacia_terrain2d_set_profile,
    acacia_terrain2d_set_sort_layer, acacia_terrain2d_set_sort_order, acacia_terrain2d_set_spline_detail,
    acacia_terrain2d_set_stretch_uv, acacia_terrain2d_set_update_collider, acacia_terrain2d_set_world_space_uv,
};
pub use test_fixtures::acacia_terrain2d_test_world_attach;
pub use types::FfiShapePoint;

pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&["acacia.terrain.shapeprofile"]);
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "terrain2d",
    exports: [
        acacia_shape_outline_compute,
        acacia_shape_outline_evaluate,
        acacia_shape_outline_find_nearest,
        acacia_shape_outline_is_clockwise,
        acacia_shape_outline_split,
        acacia_terrain2d_get_collider_detail,
        acacia_terrain2d_get_collider_offset,
        acacia_terrain2d_get_color,
        acacia_terrain2d_get_corner_angle_threshold,
        acacia_terrain2d_get_fill_pixels_per_unit,
        acacia_terrain2d_get_is_open_ended,
        acacia_terrain2d_get_local_bounds,
        acacia_terrain2d_get_outline,
        acacia_terrain2d_get_point,
        acacia_terrain2d_get_point_count,
        acacia_terrain2d_get_points,
        acacia_terrain2d_get_profile,
        acacia_terrain2d_get_sort_layer,
        acacia_terrain2d_get_sort_order,
        acacia_terrain2d_get_spline_detail,
        acacia_terrain2d_get_stretch_uv,
        acacia_terrain2d_get_update_collider,
        acacia_terrain2d_get_world_space_uv,
        acacia_terrain2d_insert_point,
        acacia_terrain2d_remove_point,
        acacia_terrain2d_set_collider_detail,
        acacia_terrain2d_set_collider_offset,
        acacia_terrain2d_set_color,
        acacia_terrain2d_set_corner_angle_threshold,
        acacia_terrain2d_set_fill_pixels_per_unit,
        acacia_terrain2d_set_is_open_ended,
        acacia_terrain2d_set_point,
        acacia_terrain2d_set_points,
        acacia_terrain2d_set_profile,
        acacia_terrain2d_set_sort_layer,
        acacia_terrain2d_set_sort_order,
        acacia_terrain2d_set_spline_detail,
        acacia_terrain2d_set_stretch_uv,
        acacia_terrain2d_set_update_collider,
        acacia_terrain2d_set_world_space_uv,
        acacia_terrain2d_test_world_attach,
    ],
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

pub mod ffi_types {
    include!("ffi_types_terrain2d.rs");
}
