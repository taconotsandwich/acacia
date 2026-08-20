mod component;
pub use component::{acacia_light_get, acacia_light_set};
pub(crate) use component::{validate_light, write_light};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/light/mod.rs"]
mod tests;
