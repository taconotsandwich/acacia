use crate::data_fields::builtin_engine_data_schema;
use crate::material_fields::is_material_type;
use crate::state::EditorState;
use acacia_import::ProjectImportService;

use super::asset_field_edit::{
    read_data_type_header, set_project_data_field_journaled, set_project_material_field_journaled,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use super::is_timeline_type;
use super::paths::{
    open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use super::timeline::{TimelineFieldEdit, set_project_timeline_field_journaled};
use super::{
    AssetFilesystemOperation, EditorProjectError, begin_journaled_asset_write,
    load_data_asset_manifest,
};

/// Edit one editable parameter of an asset, dispatching on the asset kind.
///
/// `field_key` is the inspector row's source-authored field name. The edit is
/// journaled into the returned [`AssetFilesystemOperation`] so undo/redo restore
/// the exact prior state, and the source asset is reimported so a running
/// viewport observes the change.
pub fn set_project_asset_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if field_key.starts_with('/') {
        return super::import_settings::set_project_importer_setting_journaled(
            service, state, asset_id, field_key, value,
        );
    }

    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;

    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();

    // A `.acaciadata` carries a `type` header that selects its editor: a timeline
    // routes to the timeline field path, a harvested data type to the data path.
    // Materials, non-`.acaciadata` files, and data files with no known schema fall
    // through to the material path, which produces the appropriate not-editable error.
    if extension == "acaciadata" {
        if let Some(type_header) = read_data_type_header(&source_file) {
            #[cfg(feature = "editor-package-acacia-timeline")]
            if is_timeline_type(&type_header) {
                return set_project_timeline_field_journaled(TimelineFieldEdit {
                    service,
                    state,
                    project_dir,
                    write,
                    before_generation_sha256,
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
                        service,
                        state,
                        project_dir,
                        write,
                        before_generation_sha256,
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
        service,
        state,
        project_dir,
        write,
        before_generation_sha256,
        id,
        asset_id,
        source_file,
        field_key,
        value,
    )
}
