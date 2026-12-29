//! The asset operations, as safe Rust over an explicit `&World`.
//!
//! Resolving a handle, loading by key or by id, asking the catalog a question
//! and reading an untyped payload are engine operations, not marshalling. They
//! live here so that both scripting hosts can reach them: the managed host
//! through the C entry points in `acacia-scripting-ffi`, which validate their
//! arguments and turn an [`AssetOpError`] back into a status code, and a Rust
//! script host directly.
//!
//! Nothing in here takes a raw pointer, reads the thread-local world pointer or
//! touches the managed error buffer. The world arrives as an argument and a
//! failure comes back as a value.
//!
//! The handle table is process-global and stays host-side. A Rust script plugin
//! is a separate image with its own statics; it must reach this table through
//! the host rather than link a second copy of it.

mod catalog;
mod error;
mod group;
mod handles;
mod loading;
mod payload;
mod registry;

pub use catalog::{
    add_catalog, asset_path, dependency_at, dependency_count, dependent_at, dependent_count, id_for_key, raw_bytes,
    resident_count, type_name_for_id, unload_label,
};
pub use error::AssetOpError;
pub use group::{
    dispose_group, group_error_at, group_error_count, group_failed_count, group_has_failed, group_is_complete,
    group_loaded_count, group_total_count, load_group, load_label, preload_label,
};
pub use handles::{handle_asset_id, handle_error_message, handle_progress, handle_state};
pub use loading::{get_loaded_by_id, load_by_id, load_by_key, reload_from_bytes};
pub use payload::{binary_asset, binary_asset_len, text_asset};
pub use registry::{
    AssetHandleEntry, add_asset_ref, alloc_asset_handle, asset_handles, loaded_asset, release_asset_handle,
    store_loader_handle, typed_asset_handle, with_loaded_asset,
};

#[cfg(test)]
#[path = "tests/assets/mod.rs"]
mod tests;

use acacia_ecs::World;
use acacia_loader::AssetServer;

/// The one place an operation reaches the server the world holds.
fn asset_server(world: &World) -> Result<acacia_ecs::Borrow<'_, AssetServer>, AssetOpError> {
    world.get_resource::<AssetServer>().ok_or(AssetOpError::NoAssetServer)
}

/// The mutable counterpart, for the operations that change the server itself.
fn asset_server_mut(world: &mut World) -> Result<acacia_ecs::MutRef<'_, AssetServer>, AssetOpError> {
    world
        .get_resource_mut::<AssetServer>()
        .ok_or(AssetOpError::NoAssetServer)
}
