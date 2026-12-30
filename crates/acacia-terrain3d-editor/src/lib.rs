#![forbid(unsafe_code)]

//! Editor tooling for 3D terrain assets (`acacia.terrain.terraindata`).

/// Catalog package owning `acacia-terrain3d-editor`.
pub const PACKAGE: &str = "acacia-terrain3d";

/// Plugin name recorded on host providers registered by `acacia-terrain3d-editor`.
pub const PLUGIN_NAME: &str = "acacia_terrain3d_editor";

#[cfg(feature = "host")]
pub mod create;
#[cfg(feature = "shell")]
mod shell;

/// Registers 3D terrain editor providers into `registry`.
pub fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "host")]
    {
        registry.add(create::NEW_ASSET);
        registry.add(create::NEW_TEMPLATE);
    }
    let _ = registry;
}
