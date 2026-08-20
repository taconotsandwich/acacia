mod component;
pub use component::{acacia_light2d_get, acacia_light2d_set};
pub(crate) use component::{validate_light2d, write_light2d};

mod shadow_caster;
pub use shadow_caster::{
    acacia_shadow_caster2d_clear, acacia_shadow_caster2d_get, acacia_shadow_caster2d_set,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/light2d/mod.rs"]
mod tests;
