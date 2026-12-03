#![forbid(unsafe_code)]

//! Editor tooling for zone profiles, name scopes, zone layer masks, 2D/3D
//! shape gizmos and drag handles, and runtime zone query inspection.

/// Catalog package owning `acacia-zone-editor`.
pub const PACKAGE: &str = "acacia-core";

/// Plugin name recorded on host providers registered by `acacia-zone-editor`.
pub const PLUGIN_NAME: &str = "acacia_zone_editor";

#[cfg(any(feature = "host", feature = "runtime"))]
pub mod debugger;
#[cfg(feature = "host")]
pub mod gizmos;
#[cfg(feature = "host")]
pub mod layers;
#[cfg(feature = "host")]
pub mod name_scope;
#[cfg(feature = "host")]
pub mod profile;
#[cfg(feature = "runtime")]
pub mod runtime;
#[cfg(feature = "shell")]
pub mod tools;

/// Registers zone editor host extensions, shell windows/tools, and runtime
/// inspection providers into `registry`.
pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "host")]
    {
        registry.add(profile::inspector::ASSET_KIND);
        registry.add(profile::inspector::NEW_ASSET);
        registry.add(profile::inspector::INSPECTOR_ACTIONS);
    }
    #[cfg(feature = "runtime")]
    {
        runtime::register_runtime();
    }
    let _ = registry;
}
