#[cfg(test)]
use acacia_asset::{
    ImportTarget, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration, ImporterImplementation, ImporterMetadata,
    ImporterSettingsSchema, registry::AssetRegistry,
};
#[cfg(test)]
use acacia_core::AssetId;
#[cfg(test)]
use acacia_node::{NodeFile, write_node_file};
#[cfg(test)]
use acacia_project::{manifest::ProjectManifest, scaffold};
#[cfg(test)]
use std::path::{Path, PathBuf};

#[cfg(test)]
fn test_importer_catalog(importer_id: &str, extension: &str) -> ImporterCatalog {
    let declaration = ImporterDeclaration::new(
        ImporterMetadata::new(importer_id, "test-catalog", "acacia-core", [extension]),
        ImporterSettingsSchema::empty(),
    )
    .expect("construct test importer declaration");
    let entry = ImporterCatalogEntry::new(declaration, ImporterImplementation::BuiltIn, "acacia-test-engine")
        .expect("construct test importer catalog entry");
    ImporterCatalog::new(vec![entry]).expect("construct test importer catalog")
}

#[cfg(test)]
use crate::state::{AssetLifecycleState, InspectorField, ScriptBehaviorEntry};

#[path = "project/asset_bytes.rs"]
mod asset_bytes;
#[path = "project/asset_create.rs"]
mod asset_create;
#[path = "project/asset_document.rs"]
pub mod asset_document;
#[path = "project/asset_field_dispatch.rs"]
mod asset_field_dispatch;
#[path = "project/asset_field_edit.rs"]
mod asset_field_edit;
#[path = "project/asset_folders.rs"]
mod asset_folders;
#[path = "project/asset_import.rs"]
mod asset_import;
#[path = "project/asset_lifecycle.rs"]
mod asset_lifecycle;
#[path = "project/asset_registry.rs"]
mod asset_registry;
#[path = "project/build.rs"]
mod build;
mod collision_settings;
#[path = "project/data_inspector.rs"]
mod data_inspector;
#[path = "project/data_types.rs"]
mod data_types;
#[path = "project/document_edit.rs"]
mod document_edit;
#[path = "project/error.rs"]
mod error;
#[path = "project/import_inspection.rs"]
mod import_inspection;
#[path = "project/import_settings.rs"]
mod import_settings;
#[path = "project/input_assets.rs"]
mod input_assets;
#[path = "project/journal.rs"]
mod journal;
#[path = "project/lifecycle.rs"]
mod lifecycle;
#[path = "project/managed_importers.rs"]
mod managed_importers;
pub use managed_importers::{EnvOverrides, editor_dotnet_dir, resolve_editor_dotnet_dir};
#[path = "project/curve_keys.rs"]
mod curve_keys;
#[path = "project/material_inspector.rs"]
mod material_inspector;
#[path = "project/native_plugin_freshness.rs"]
mod native_plugin_freshness;
#[path = "project/node_asset.rs"]
mod node_asset;
#[path = "project/package_manifest_refresh.rs"]
mod package_manifest_refresh;
#[path = "project/paths.rs"]
mod paths;
mod project_lock;
#[path = "project/script_freshness.rs"]
mod script_freshness;
#[path = "project/scripts/mod.rs"]
mod scripts;
#[path = "project/settings.rs"]
mod settings;
mod settings_tables;
mod tag_settings;
#[cfg(test)]
use acacia_api_manifest::NATIVE_BEHAVIOR_MANIFEST_FILE;
#[cfg(test)]
use acacia_paths::EDITOR_SCRIPTS_NATIVE_DIR;
#[cfg(test)]
use acacia_scripting_build::msbuild_property_arg;
pub use asset_bytes::{
    RewriteProjectAssetFile, project_asset_source_revision, read_project_asset_bytes, rewrite_project_assets_journaled,
    write_project_asset_bytes_journaled,
};
pub(crate) use asset_bytes::{resolve_tilemap_data_path, unique_project_asset_path};
pub use asset_create::{
    NewProjectAssetFile, create_data_asset, create_material_asset, create_project_asset,
    create_project_assets_journaled, create_unimported_project_asset,
};
pub use asset_document::{AssetDocument, OnImportFailure, SourceRewrite};
pub use asset_field_dispatch::set_project_asset_field_journaled;
pub use asset_field_edit::{DataFieldEdit, edit_project_data_fields_journaled};
pub(crate) use asset_folders::{
    create_asset_folder_journaled, delete_asset_folder_journaled, record_asset_folder_journaled,
};
pub use asset_import::{
    ProjectImportOptions, apply_background_import_outcome, import_project_asset, import_project_asset_with_options,
    imported_project_asset_ids, project_asset_import_source, reimport_project_asset, reimport_stale_project_assets,
};
pub(crate) use asset_import::{
    import_project_asset_sources, journal_background_import, preserve_independent_imports, stale_project_asset_sources,
};
#[cfg(any(test, feature = "import-worker-fixtures"))]
pub use asset_lifecycle::fixture_worker_executable;
#[cfg(test)]
pub(super) use asset_lifecycle::project_import_service_for_project_target;
pub(super) use asset_lifecycle::{
    AssetLifecycleScan, AssetRegistryRefreshFailure, PreparedAssetRegistryRefresh, asset_entries_after_edit,
    asset_entries_from_import_transaction, asset_entry_from_registry_entry, begin_journaled_asset_write,
    commit_project_asset_write, committed_generation, import_project_file, load_asset_registry_with_scan,
    load_data_asset_manifest, prepare_asset_registry_refresh_with_write, project_import_service_for_project,
    refresh_data_asset_type_names, register_project_source_asset, stale_source_paths_from_assets,
    validate_asset_registry_for_project,
};
pub use asset_lifecycle::{load_asset_registry, project_import_dependency_index, project_importable_extensions};
pub use build::{
    BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorScriptMetadata, RouteWorker, RouteWorkerError,
    ScriptBuildProgress, ScriptBuildReport, build_project_scripts, prepare_build_scripts_params, prepare_route_worker,
    resolve_acacia_binary, run_build_scripts_blocking,
};
#[cfg(test)]
use build::{
    ENGINE_BUILD_STAGE, editor_script_build_args, ensure_editor_engine_dll, ensure_source_generator_dll,
    lock_output_root, managed_packages_for_manifest, prepare_editor_dotnet_tools, require_script_metadata_artifacts,
    resolve_editor_dotnet_tools, run_cancellable_command,
};
pub use curve_keys::{
    CurveKeyEdit, CurveRules, CurveValueKind, apply_key_edit, key_value_text, timeline_number, timeline_number_f64,
    trim_float, write_keys,
};
pub use data_inspector::read_data_document;
#[cfg(test)]
use data_inspector::{DATA_HINT_GROUP, data_kind_label};
use data_types::is_animation_clip_data_type;
pub use data_types::is_timeline_type;
pub use error::EditorProjectError;
pub use input_assets::{InputRenameTarget, rename_input_journaled};
use journal::{AssetFileMove, AssetFileRewrite};
pub use journal::{AssetFilesystemOperation, SettingsFileRewrite};
#[cfg(test)]
pub(crate) use journal::{replay_counts, reset_replay_counts};
pub use lifecycle::{
    LoadedProjectInfo, create_project_into_state, load_project_world_file, open_project_into_state,
    open_project_into_state_with_progress, save_project_world_from_state,
};
pub use native_plugin_freshness::{NativePluginBuildState, native_plugin_build_state};
pub use node_asset::{edit_node_asset_node_field_journaled, write_existing_node_asset, write_node_asset};
pub(crate) use package_manifest_refresh::{
    PackageManifestRefresh, PackageRefreshRecoveryOutcome, PendingPackageRefreshRecovery,
    recover_interrupted_package_refresh,
};
#[cfg(test)]
use paths::apply_asset_file_moves;
pub(crate) use paths::{normalize_asset_labels, registered_asset_source_file};
pub use paths::{
    normalize_asset_stem, open_project_dir_from_state, registry_source_file, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
pub(crate) use project_lock::ProjectClaim;
pub use project_lock::ProjectLock;
pub use script_freshness::{ScriptBuildState, built_script_assembly, script_build_state};
pub use scripts::DATA_MANIFEST_FILE;
pub(crate) use scripts::DATA_MANIFEST_SCHEMA;
pub(crate) use scripts::load_native_script_behaviors;
#[cfg(test)]
use scripts::project_script_namespace;
#[cfg(test)]
use scripts::{
    BEHAVIOR_MANIFEST_FILE, DESCRIPTOR_MANIFEST_FILE, DescriptorManifestStatus, load_script_descriptors,
    parse_native_script_behaviors, parse_script_descriptors, reference_editor_metadata_from_field_map,
};
pub use scripts::{NO_SCRIPT_BUILD_MESSAGE, create_project_script_asset, project_builds_scripts, write_project_script};
use scripts::{
    canonicalize_node_file_script_fields, descriptor_status_console, load_reference_editor_metadata,
    load_script_behavior_manifest, report_descriptor_manifest_status, script_manifest_console_level,
};
pub use settings::{
    edit_project_setting_list_journaled, edit_project_settings_journaled, project_settings_revision,
    set_project_setting_journaled,
};
pub(crate) use settings::{player_settings_file, player_window_size};
pub use settings_tables::SettingsTableEditor;
pub(crate) use settings_tables::table_editors;
#[cfg(test)]
use std::process::Command;

pub use asset_registry::records::UnappliedAssetEdit;
pub(crate) use asset_registry::records::{
    RecordedAssetPlace, record_deleted_asset_journaled, record_moved_asset_journaled, require_asset_labels,
    require_stale_asset, require_unregistered_source,
};
pub use asset_registry::{
    ProjectAssetRefreshMode, ProjectAssetRefreshOptions, ProjectAssetRefreshOutcome, delete_project_asset_journaled,
    get_project_asset_by_path, move_project_asset_journaled, refresh_project_assets,
    refresh_project_assets_after_script_build, refresh_project_assets_with_options, register_project_asset,
    rename_project_asset_journaled, rescan_project_assets, set_project_asset_labels_journaled,
};
pub(crate) use asset_registry::{asset_replays_stranded, import_generation};

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;
