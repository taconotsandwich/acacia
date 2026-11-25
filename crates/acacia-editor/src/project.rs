#[cfg(test)]
use acacia_asset::{
    ImportStage, ImportTarget, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration,
    ImporterImplementation, ImporterMetadata, ImporterSettingsSchema, registry::AssetRegistry,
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
fn test_importer_catalog(
    importer_id: &str,
    extension: &str,
    stage: ImportStage,
) -> ImporterCatalog {
    let declaration = ImporterDeclaration::new(
        ImporterMetadata::new(
            importer_id,
            "test-catalog",
            "acacia-core",
            [extension],
            stage,
        ),
        ImporterSettingsSchema::empty(),
    )
    .expect("construct test importer declaration");
    let entry = ImporterCatalogEntry::new(
        declaration,
        ImporterImplementation::BuiltIn,
        "acacia-test-engine",
    )
    .expect("construct test importer catalog entry");
    ImporterCatalog::new(vec![entry]).expect("construct test importer catalog")
}

#[cfg(all(test, feature = "editor-package-acacia-animation3d"))]
use crate::data_fields::DataAssetManifest;
#[cfg(all(test, feature = "editor-package-acacia-animation3d"))]
use crate::state::NodeDimension;
#[cfg(test)]
use crate::state::{AssetLifecycleState, InspectorField};
#[cfg(test)]
use crate::state::{ScriptBehaviorEntry, ScriptDimension};
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use crate::state::{TimelineClipView, TimelineSampleEdit, TimelineSampleValue, TimelineTrackView};

#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "project/animation.rs"]
mod animation;
#[path = "project/asset_bytes.rs"]
mod asset_bytes;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "project/skeleton.rs"]
mod skeleton;
#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
pub(crate) use skeleton::read_imported_skeleton;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub(crate) use skeleton::{inspect_skeleton, selected_skeleton_view, skeleton_view_for_asset};
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "project/clip_preview.rs"]
mod clip_preview;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub(crate) use clip_preview::{focused_clip_view, imported_clip_view, read_clip_preview};
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "project/retarget.rs"]
mod retarget;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub(crate) use retarget::{
    commit_retarget_map_edit, create_retarget_map, open_retarget_map_source, read_retarget_preview,
    read_retarget_skeletons,
};
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "project/montage.rs"]
mod montage;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub(crate) use montage::{
    commit_montage_edit, create_montage_asset, open_montage_source, read_montage_player,
};
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "project/motion_database.rs"]
mod motion_database;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub(crate) use motion_database::{
    check_motion_database, commit_motion_database_edit, create_motion_database_asset,
    open_motion_database_source, read_motion_database_retarget,
};
#[path = "project/asset_create.rs"]
mod asset_create;
#[path = "project/asset_document.rs"]
mod asset_document;
#[path = "project/asset_field_dispatch.rs"]
mod asset_field_dispatch;
#[path = "project/asset_field_edit.rs"]
mod asset_field_edit;
#[path = "project/asset_import.rs"]
mod asset_import;
#[path = "project/asset_lifecycle.rs"]
mod asset_lifecycle;
#[path = "project/asset_registry.rs"]
mod asset_registry;
#[path = "project/build.rs"]
mod build;
mod collision_settings;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "project/css_authoring.rs"]
mod css_authoring;
#[path = "project/data_inspector.rs"]
mod data_inspector;
#[path = "project/data_types.rs"]
mod data_types;
#[path = "project/document_edit.rs"]
mod document_edit;
#[path = "project/error.rs"]
mod error;
#[cfg(feature = "editor-package-acacia-graph")]
#[path = "project/graph.rs"]
mod graph;
#[path = "project/import_inspection.rs"]
mod import_inspection;
#[path = "project/import_settings.rs"]
mod import_settings;
#[path = "project/input_assets.rs"]
mod input_assets;
#[path = "project/input_settings.rs"]
mod input_settings;
#[path = "project/journal.rs"]
mod journal;
#[path = "project/lifecycle.rs"]
mod lifecycle;
#[path = "project/managed_importers.rs"]
mod managed_importers;
pub use managed_importers::{EnvOverrides, editor_dotnet_dir, resolve_editor_dotnet_dir};
#[cfg(any(
    feature = "editor-package-acacia-timeline",
    feature = "editor-package-acacia-animation3d"
))]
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
#[path = "project/script_freshness.rs"]
mod script_freshness;
#[path = "project/scripts/mod.rs"]
mod scripts;
#[path = "project/settings.rs"]
mod settings;
mod tag_settings;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "project/timeline.rs"]
mod timeline;
#[cfg(feature = "editor-package-acacia-tweening")]
mod tween;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "project/ui_authoring.rs"]
mod ui_authoring;
#[path = "project/video_inspector.rs"]
mod video_inspector;
#[cfg(all(test, feature = "editor-package-acacia-animation3d"))]
use animation::animation_clip_inspector_fields;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub use animation::create_animation_clip_asset;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub(crate) use animation::{
    animation_clip3d_edit_key, animation_clip3d_set_sample_rate, create_sprite_clip_asset,
    make_editable_clip_copy, refresh_clip_from_source, selected_animation_view,
    selected_clip_source, sprite_animation_clip_add_frame, sprite_animation_clip_move_frame,
    sprite_animation_clip_remove_frame, sprite_animation_clip_set_direction,
    sprite_animation_clip_set_frame_sprite, sprite_animation_clip_set_key_duration,
    sprite_animation_clip_set_repeat_count, sprite_animation_clip_set_sample_rate,
};
pub use asset_bytes::{
    project_asset_source_revision, read_project_asset_bytes, write_project_asset_bytes_journaled,
};
pub(crate) use asset_bytes::{resolve_tilemap3d_data_path, unique_project_asset_path};
pub use asset_create::{create_data_asset, create_material_asset, create_primitive_mesh_asset};
pub use asset_document::AssetDocument;
pub use asset_field_dispatch::set_project_asset_field_journaled;
pub use asset_field_edit::{DataFieldEdit, edit_project_data_fields_journaled};
use asset_import::import_project_asset_sources;
pub(crate) use asset_import::preserve_independent_imports;
pub use asset_import::{
    ProjectImportOptions, apply_background_import_outcome, import_project_asset,
    import_project_asset_with_options, project_asset_import_source, project_asset_reimport_source,
    reimport_project_asset, reimport_stale_project_assets,
};
#[cfg(test)]
pub(super) use asset_lifecycle::project_import_service_for_project_target;
pub(super) use asset_lifecycle::{
    AssetLifecycleScan, AssetRegistryRefreshFailure, EditorTargetHeal,
    PreparedAssetRegistryRefresh, asset_entries_from_import_transaction, asset_entries_from_store,
    asset_entry_from_registry_entry, begin_journaled_asset_write, commit_project_asset_write,
    committed_generation, import_project_file, load_asset_registry, load_asset_registry_with_scan,
    load_data_asset_manifest, prepare_asset_registry_refresh_with_write, prepare_editor_target,
    project_import_service_for_project, refresh_data_asset_type_names,
    register_project_source_asset, stale_source_paths_from_assets,
    validate_asset_registry_for_project,
};
pub use asset_lifecycle::{project_import_dependency_index, project_importable_extensions};
pub use build::{
    BuildCancelHandle, BuildOutcome, BuildScriptsParams, PlatformBuildError, PlatformBuildParams,
    PlatformBuildSummary, PlayerBuildOptions, build_project_player, build_project_scripts,
    player_build_args, prepare_build_scripts_params, prepare_platform_build_params,
    run_build_scripts_blocking, run_platform_build_blocking,
};
#[cfg(test)]
use build::{
    EditorDotnetToolSource, editor_script_build_args, ensure_source_generator_dll,
    managed_packages_for_manifest, msbuild_property_arg, require_script_metadata_artifacts,
    resolve_editor_dotnet_tools_from_candidates, resolve_editor_dotnet_tools_in,
    run_cancellable_command, run_streaming_command, workspace_root,
};
use build::{resolve_engine_paths, write_directory_build_props_if_available};
#[cfg(feature = "editor-package-acacia-ui")]
pub use css_authoring::edit_css_stylesheet_field_journaled;
#[cfg(any(
    feature = "editor-package-acacia-timeline",
    feature = "editor-package-acacia-animation3d"
))]
pub use curve_keys::CurveKeyEdit;
#[cfg(all(test, feature = "editor-package-acacia-animation3d"))]
use data_inspector::data_inspector_fields;
#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-timeline"
))]
use data_inspector::read_data_document;
#[cfg(test)]
use data_inspector::{DATA_HINT_GROUP, data_kind_label};
#[cfg(feature = "editor-package-acacia-timeline")]
use data_types::TIMELINE_DATA_TYPE;
#[cfg(feature = "editor-package-acacia-animation3d")]
use data_types::{ANIMATION_CLIP_3D_DATA_TYPE, SPRITE_ANIMATION_CLIP_DATA_TYPE};
use data_types::{is_animation_clip_data_type, is_timeline_type};
pub use error::EditorProjectError;
#[cfg(feature = "editor-package-acacia-graph")]
pub use graph::create_graph_asset;
#[cfg(feature = "editor-package-acacia-graph")]
pub(crate) use graph::{asset_source_file, commit_graph_edit_journaled, open_graph_asset_source};
pub use input_assets::{InputRenameTarget, rename_input_journaled};
pub(crate) use input_settings::declared_control_schemes;
use journal::{AssetFileMove, AssetFileRewrite};
pub use journal::{AssetFilesystemOperation, SettingsFileRewrite};
pub use lifecycle::{
    LoadedProjectInfo, create_project_into_state, load_project_world_file, open_project_into_state,
    save_project_world_from_state,
};
pub use native_plugin_freshness::{NativePluginBuildState, native_plugin_build_state};
pub use node_asset::{
    edit_node_asset_node_field_journaled, write_existing_node_asset, write_node_asset,
};
pub(crate) use package_manifest_refresh::{
    PackageManifestRefresh, PackageRefreshRecoveryOutcome, PendingPackageRefreshRecovery,
    recover_interrupted_package_refresh,
};
#[cfg(test)]
use paths::apply_asset_file_moves;
#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-timeline"
))]
use paths::resolve_asset_source_file;
use paths::{existing_project_relative_file, normalize_asset_stem, writable_project_relative_file};
pub(crate) use paths::{registered_asset_source_file, write_project_file_atomically};
pub use script_freshness::{ScriptBuildState, built_script_assembly, script_build_state};
pub use scripts::DATA_MANIFEST_FILE;
pub(crate) use scripts::load_native_script_behaviors;
#[cfg(test)]
use scripts::project_script_namespace;
#[cfg(test)]
use scripts::{
    BEHAVIOR_MANIFEST_FILE, DESCRIPTOR_MANIFEST_FILE, DescriptorManifestStatus,
    NATIVE_BEHAVIOR_MANIFEST_FILE, load_script_descriptors, parse_native_script_behaviors,
    parse_script_descriptors, reference_editor_metadata_from_field_map,
};
pub(crate) use scripts::{
    DATA_MANIFEST_SCHEMA_V1, NATIVE_DATA_MANIFEST_FILE, NATIVE_DATA_MANIFEST_SCHEMA_V1,
};
use scripts::{
    EDITOR_SCRIPT_OUTPUT_DIR, canonicalize_node_file_script_fields, descriptor_status_console,
    load_reference_editor_metadata, load_script_behavior_manifest,
    report_descriptor_manifest_status, script_manifest_console_level,
};
pub use scripts::{NO_SCRIPT_BUILD_MESSAGE, create_project_script_asset, project_builds_scripts};
pub use settings::{
    edit_project_setting_list_journaled, edit_project_settings_journaled,
    project_settings_revision, set_project_setting_journaled,
};
pub(crate) use settings::{player_settings_file, player_window_size};
#[cfg(test)]
use std::process::Command;
#[cfg(feature = "editor-package-acacia-timeline")]
pub use timeline::create_timeline_asset;
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use timeline::parse_timeline_tracks;
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
use timeline::sample_timeline_table;
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) use timeline::timeline_track_is_registered;
#[cfg(feature = "editor-package-acacia-timeline")]
pub use timeline::{
    BUILTIN_TRACK_TYPES, TimelineClipContext, TimelineClipTable, TimelineFieldTarget,
    TimelineTrackDescriptor, register_timeline_track, timeline_edit_clip_payload,
    timeline_edit_key, timeline_set_field, timeline_track_types,
};
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) use timeline::{
    apply_timeline_sample, sample_selected_timeline, selected_timeline_view,
};
#[cfg(feature = "editor-package-acacia-timeline")]
pub use timeline::{
    timeline_add_clip, timeline_add_marker, timeline_add_track, timeline_move_clip,
    timeline_remove_clip, timeline_remove_marker, timeline_remove_track, timeline_trim_clip,
};
#[cfg(feature = "editor-package-acacia-tweening")]
pub(crate) use tween::{TweenPreviewAsset, selected_tween_preview_asset, selected_tween_view};
#[cfg(feature = "editor-package-acacia-tweening")]
pub use tween::{
    create_tween_asset, tween_compose, tween_insert_clip, tween_move_clip, tween_remove_clip,
    tween_set_field,
};
#[cfg(feature = "editor-package-acacia-ui")]
pub use ui_authoring::{
    create_ui_document_asset, delete_ui_document_element_journaled,
    duplicate_ui_document_element_journaled, edit_ui_document_element_field_journaled,
    edit_ui_document_stylesheet_field_journaled, insert_ui_document_element_template_journaled,
    move_ui_document_element_journaled, prepare_ui_document_authoring_ids_journaled,
    rename_ui_document_element_id_journaled, set_ui_document_style_property_journaled,
};
#[cfg(all(test, feature = "editor-package-acacia-video"))]
use video_inspector::video_inspector_fields;

pub use asset_registry::{
    ProjectAssetRefreshMode, ProjectAssetRefreshOptions, ProjectAssetRefreshOutcome,
    delete_project_asset, delete_project_asset_journaled, get_project_asset_by_path,
    move_project_asset, move_project_asset_journaled, refresh_project_assets,
    refresh_project_assets_after_script_build, refresh_project_assets_with_options,
    register_project_asset, rename_project_asset, rename_project_asset_journaled,
    rescan_project_assets, set_project_asset_labels,
};
pub(crate) use asset_registry::{asset_replays_stranded, import_generation};

#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;
