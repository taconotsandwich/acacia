pub mod bundle_staging;
pub mod cargo_workspace;
pub mod classification;
pub mod ignore;
pub mod manifest;
pub mod native_build;
pub mod native_plugin_features;
pub mod native_plugins;
pub mod platform;
pub mod play_plan;
pub mod scaffold;
pub mod toolchain;

/// Well-known UUID for the project default material asset.
/// This is the material assigned to all new mesh entities by default.
pub const DEFAULT_MATERIAL_UUID: uuid::Uuid = uuid::Uuid::from_bytes([
    0xac, 0xac, 0x1a, 0x00, 0x00, 0x00, 0x4d, 0xef, 0xa0, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
]);

#[cfg(test)]
#[path = "tests/toolchain_support.rs"]
mod toolchain_test_support;
