mod component;
pub mod overlays;
pub use component::{
    acacia_ambient_light_get, acacia_ambient_light_set, acacia_directional_light2d_get, acacia_directional_light2d_set,
    acacia_light2d_last_error, acacia_point_light2d_get, acacia_point_light2d_set, acacia_spot_light2d_get,
    acacia_spot_light2d_set,
};

mod shadow_caster;
pub use shadow_caster::{acacia_shadow_caster_clear, acacia_shadow_caster_get_shape, acacia_shadow_caster_set_shape};

pub(crate) mod commands;
mod component_probe;
mod registration;

pub use registration::register;

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-light2d-ffi",
    exports: [
        acacia_light2d_last_error,
        acacia_point_light2d_get,
        acacia_point_light2d_set,
        acacia_spot_light2d_get,
        acacia_spot_light2d_set,
        acacia_directional_light2d_get,
        acacia_directional_light2d_set,
        acacia_ambient_light_get,
        acacia_ambient_light_set,
        acacia_shadow_caster_get_shape,
        acacia_shadow_caster_set_shape,
        acacia_shadow_caster_clear,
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

pub mod ffi_types {
    use acacia_scripting_core::types::FfiTextureRef;

    include!("ffi_types_light2d.rs");
}
