#![forbid(unsafe_code)]

//! Editor tooling for networked games: the plans Play starts one with, and the
//! window that shows their network sessions.

/// Catalog package owning `acacia-net-editor`.
pub const PACKAGE: &str = "acacia-networking";

/// Plugin name recorded on host providers registered by `acacia-net-editor`.
pub const PLUGIN_NAME: &str = "acacia_net_editor";

#[cfg(feature = "shell")]
mod network;
#[cfg(feature = "host")]
mod play_plans;

/// Registers the networking editor host extensions into `registry`.
pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "host")]
    {
        registry.add(play_plans::SERVER_AND_CLIENTS);
        registry.add(play_plans::HOST_AND_CLIENTS);
        registry.add(play_plans::SERVERS_AND_CLIENTS);
    }
    let _ = registry;
}
