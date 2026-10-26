mod component;
mod lightmap;
pub use lightmap::acacia_lightmap_data_values;
mod probe_volume;
mod reflection;
pub use component::{acacia_light_get, acacia_light_set};
pub(crate) use component::{validate_light, write_light};
pub use probe_volume::{
    acacia_probe_volume_data_values, acacia_probe_volume_get, acacia_probe_volume_set,
};
pub use reflection::{
    acacia_reflection_probe_data_values, acacia_reflection_probe_get,
    acacia_reflection_probe_request_capture, acacia_reflection_probe_set,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/light/mod.rs"]
mod tests;
