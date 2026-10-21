mod component;
mod reflection;
pub use component::{acacia_light_get, acacia_light_set};
pub(crate) use component::{validate_light, write_light};
pub use reflection::{
    acacia_reflection_probe_data_bytes, acacia_reflection_probe_get, acacia_reflection_probe_set,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/light/mod.rs"]
mod tests;
