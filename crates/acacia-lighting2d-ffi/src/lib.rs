mod component;
pub mod overlays;
pub use component::{acacia_light2d_get, acacia_light2d_set};
pub(crate) use component::{validate_light2d, write_light2d};

mod shadow_caster;
pub use shadow_caster::{
    acacia_shadow_caster2d_clear, acacia_shadow_caster2d_get, acacia_shadow_caster2d_set,
};

pub(crate) mod commands;
mod component_probe;
mod registration;

pub use registration::register;

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-lighting2d-ffi",
    exports: [
        acacia_light2d_get,
        acacia_light2d_set,
        acacia_shadow_caster2d_get,
        acacia_shadow_caster2d_set,
        acacia_shadow_caster2d_clear,
    ],
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

#[cfg(test)]
#[path = "tests/overlays.rs"]
mod overlay_tests;

pub mod types;

#[cfg(test)]
#[path = "tests/ffi_types.rs"]
mod ffi_type_tests;
