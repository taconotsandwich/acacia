//! The C ABI surface of the navigation settings both dimensions share: the
//! per-agent-type area costs and the debug-draw configuration. The path
//! queries stay with the navigation world they read.

mod area_costs;
pub mod component;
mod navigation_debug;
pub mod query;
pub mod status;

pub use area_costs::{acacia_nav_get_area_cost, acacia_nav_set_area_cost};
pub use navigation_debug::{
    acacia_nav_debug_get_flags, acacia_nav_debug_get_overlay_alpha, acacia_nav_debug_set_enabled,
    acacia_nav_debug_set_flags, acacia_nav_debug_set_overlay_alpha,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-navigation-ffi",
    exports: [
        acacia_nav_set_area_cost,
        acacia_nav_get_area_cost,
        acacia_nav_debug_set_enabled,
        acacia_nav_debug_set_flags,
        acacia_nav_debug_get_flags,
        acacia_nav_debug_set_overlay_alpha,
        acacia_nav_debug_get_overlay_alpha,
    ],
}

pub fn register() {
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
