mod component;
mod lightmap;
pub use lightmap::acacia_lightmap_data_values;
mod probe_volume;
mod record;
mod reflection;
pub use component::{
    acacia_directional_light3d_get, acacia_directional_light3d_set, acacia_disc_light_get,
    acacia_disc_light_get_luminance, acacia_disc_light_get_range, acacia_disc_light_set, acacia_point_light3d_get,
    acacia_point_light3d_set, acacia_rect_light_get, acacia_rect_light_get_luminance, acacia_rect_light_get_range,
    acacia_rect_light_set, acacia_spot_light3d_get, acacia_spot_light3d_set,
};
pub use probe_volume::{
    acacia_probe_volume_data_values, acacia_probe_volume_get, acacia_probe_volume_set_blend_distance,
    acacia_probe_volume_set_priority,
};
pub use record::acacia_light3d_last_error;
pub use reflection::{
    acacia_reflection_probe_data_values, acacia_reflection_probe_get, acacia_reflection_probe_request_capture,
    acacia_reflection_probe_set,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/light/mod.rs"]
mod tests;
