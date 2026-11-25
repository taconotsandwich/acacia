mod agent;
pub use agent::{
    FfiOffMeshLinkData, acacia_nav_agent_complete_off_mesh_link,
    acacia_nav_agent_get_current_off_mesh_link, acacia_nav_agent_get_current_off_mesh_link_tag,
    acacia_nav_agent_get_desired_velocity, acacia_nav_agent_get_destination,
    acacia_nav_agent_get_path, acacia_nav_agent_get_velocity, acacia_nav_agent_has_path,
    acacia_nav_agent_has_reached, acacia_nav_agent_is_on_off_mesh_link, acacia_nav_agent_move,
    acacia_nav_agent_path_pending, acacia_nav_agent_remaining_distance,
    acacia_nav_agent_reset_path, acacia_nav_agent_set_destination, acacia_nav_agent_warp,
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
    domain: "acacia-navigation3d-ffi",
    exports: [
        acacia_nav_agent_set_destination,
        acacia_nav_agent_reset_path,
        acacia_nav_agent_move,
        acacia_nav_agent_warp,
        acacia_nav_agent_complete_off_mesh_link,
        acacia_nav_agent_get_velocity,
        acacia_nav_agent_get_desired_velocity,
        acacia_nav_agent_has_path,
        acacia_nav_agent_path_pending,
        acacia_nav_agent_is_on_off_mesh_link,
        acacia_nav_agent_get_current_off_mesh_link,
        acacia_nav_agent_get_current_off_mesh_link_tag,
        acacia_nav_agent_has_reached,
        acacia_nav_agent_get_destination,
        acacia_nav_agent_remaining_distance,
        acacia_nav_agent_get_path,
    ],
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
