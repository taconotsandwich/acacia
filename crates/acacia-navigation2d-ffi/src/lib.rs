mod agent;
pub use agent::{
    acacia_nav_agent2d_get_desired_velocity, acacia_nav_agent2d_get_destination,
    acacia_nav_agent2d_get_path, acacia_nav_agent2d_get_velocity, acacia_nav_agent2d_has_path,
    acacia_nav_agent2d_has_reached, acacia_nav_agent2d_move, acacia_nav_agent2d_path_pending,
    acacia_nav_agent2d_remaining_distance, acacia_nav_agent2d_reset_path,
    acacia_nav_agent2d_set_destination, acacia_nav_agent2d_warp,
};

mod component_probe;

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-navigation2d-ffi",
    exports: [
        acacia_nav_agent2d_set_destination,
        acacia_nav_agent2d_reset_path,
        acacia_nav_agent2d_move,
        acacia_nav_agent2d_warp,
        acacia_nav_agent2d_get_velocity,
        acacia_nav_agent2d_get_desired_velocity,
        acacia_nav_agent2d_has_path,
        acacia_nav_agent2d_path_pending,
        acacia_nav_agent2d_has_reached,
        acacia_nav_agent2d_get_destination,
        acacia_nav_agent2d_remaining_distance,
        acacia_nav_agent2d_get_path,
    ],
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
