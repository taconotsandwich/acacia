use crate::data_fields::builtin_engine_data_schema;
use crate::import_fields::import_fields_for_extension;
use crate::material_fields::is_material_type;
use crate::state::EditorState;

use super::asset_field_edit::{
    read_data_type_header, set_project_data_field_journaled, set_project_material_field_journaled,
};
use super::import_edit::set_project_asset_import_field_journaled;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::is_timeline_type;
use super::paths::{
    open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use super::timeline::{set_project_timeline_field_journaled, TimelineFieldEdit};
use super::{
    load_data_asset_manifest, read_asset_registry, AssetFilesystemOperation, EditorProjectError,
};

/// Edit one editable parameter of an asset, dispatching on the asset kind.
///
/// `field_key` is the inspector row's `field_key`, which equals the raw TOML key
/// (no section prefix), consistent with the "Material" and "Import" sections.
/// Material `.acaciadata` sources route to the material editor (editing the
/// source in place); sprite/texture and audio sources route to the import-
/// settings editor (editing the `.spriteimport` / `.audioimport` sidecar). The
/// edit is journaled into the returned [`AssetFilesystemOperation`] so undo/redo
/// restore the exact prior state, and the source asset is reimported so a running
/// viewport observes the change.
pub fn set_project_asset_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;

    // Dispatch on the source extension: sprite/texture and audio assets carry an
    // import-settings sidecar; everything else (materials) is edited in place.
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if let Some((import_kind, descriptors)) = import_fields_for_extension(&extension) {
        return set_project_asset_import_field_journaled(
            state,
            &project_dir,
            &registry,
            id,
            asset_id,
            &source_file,
            import_kind,
            &descriptors,
            field_key,
            value,
        );
    }

    // A `.acaciadata` carries a `type` header that selects its editor: a timeline
    // routes to the timeline field path, a harvested data type to the data path.
    // Materials, non-`.acaciadata` files, and data files with no known schema fall
    // through to the material path, which produces the appropriate not-editable error.
    if extension == "acaciadata" {
        if let Some(type_header) = read_data_type_header(&source_file) {
            #[cfg(feature = "editor-package-acacia-timeline")]
            if is_timeline_type(&type_header) {
                return set_project_timeline_field_journaled(TimelineFieldEdit {
                    state,
                    project_dir,
                    registry,
                    id,
                    asset_id,
                    source_file,
                    field_key,
                    value,
                });
            }
            if !is_material_type(&type_header) {
                let manifest = load_data_asset_manifest(&project_dir);
                if let Some(schema) = manifest
                    .lookup(&type_header)
                    .cloned()
                    .or_else(|| builtin_engine_data_schema(&type_header))
                {
                    return set_project_data_field_journaled(
                        state,
                        project_dir,
                        registry,
                        id,
                        asset_id,
                        source_file,
                        &schema,
                        field_key,
                        value,
                    );
                }
                // A data file whose type is not in the (possibly never-built)
                // manifest is not editable through the material path either; give
                // a data-specific error rather than the misleading "not a material".
                return Err(EditorProjectError::NotEditableDataAsset(
                    asset_id.to_string(),
                ));
            }
        }
    }

    set_project_material_field_journaled(
        state,
        project_dir,
        registry,
        id,
        asset_id,
        source_file,
        field_key,
        value,
    )
}
