//! Asset database FFI -- allows C# scripts to query and manipulate
//! project assets via a thread-local shared state.
//!
//! The implementation is split by concern into focused submodules; this
//! entrypoint only wires them together and re-exports the public surface so
//! every external caller of `ffi::asset_database::*` compiles unchanged.
//!
//! - [`state`]: the id<->path index, dependency graph, and shared statics.
//! - [`path`]: path normalization/resolution and FFI marshalling helpers.
//! - [`fs_ops`]: filesystem-mutation FFI (delete/rename/move/import/...).
//! - [`query`]: read-only lookup and dependency-query FFI.
//! - [`labels`]: per-asset label storage and batch-editing FFI.

#[path = "asset_database/fs_ops.rs"]
mod fs_ops;
#[path = "asset_database/labels.rs"]
mod labels;
#[path = "asset_database/path.rs"]
mod path;
#[path = "asset_database/query.rs"]
mod query;
#[path = "asset_database/state.rs"]
mod state;

#[cfg(test)]
#[path = "asset_database/tests.rs"]
mod tests;

pub use state::{
    clear_project_assets_path, get_project_assets_path, path_for_asset_id, set_project_assets_path,
    update_asset_database, AssetDatabaseState, BATCH_DEPTH, REFRESH_REQUESTED,
};

pub use path::acacia_asset_db_free;

pub use fs_ops::{
    acacia_asset_db_copy, acacia_asset_db_create_folder, acacia_asset_db_delete,
    acacia_asset_db_import, acacia_asset_db_is_folder, acacia_asset_db_move,
    acacia_asset_db_refresh, acacia_asset_db_rename, acacia_asset_db_trash,
};

pub use query::{
    acacia_asset_db_find, acacia_asset_db_find_filtered, acacia_asset_db_find_in_folders,
    acacia_asset_db_get_dependencies, acacia_asset_db_get_dependents,
    acacia_asset_db_get_sub_folders, acacia_asset_db_get_type, acacia_asset_db_id_to_path,
    acacia_asset_db_list_directory, acacia_asset_db_path_to_id,
};

pub use labels::{
    acacia_asset_db_get_labels, acacia_asset_db_set_labels, acacia_asset_db_start_batch,
    acacia_asset_db_stop_batch,
};
