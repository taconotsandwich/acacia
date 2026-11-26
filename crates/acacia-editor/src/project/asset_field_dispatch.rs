use crate::material_fields::is_material_type;
use crate::state::EditorState;
use acacia_import::ProjectImportService;

use super::asset_document::AssetDocument;
use super::asset_field_edit::{
    DataFieldEdit, data_type_schema, edit_data_document, not_editable_data_asset,
    set_project_material_field_journaled,
};
use super::{AssetFilesystemOperation, EditorProjectError};
use crate::package::{AssetKindClaim, asset_kinds};

/// Edit one editable parameter of an asset, dispatching on the asset kind.
///
/// `field_key` is the inspector row's source-authored field name; a data
/// asset's may be a path into its collections, such as `waves[2].delay`. The
/// edit is journaled into the returned [`AssetFilesystemOperation`] so
/// undo/redo restore the exact prior state, and the source asset is reimported
/// so a running viewport observes the change.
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

    let document = AssetDocument::open(state, asset_id)?;
    let kinds = asset_kinds();

    // A kind a package claims by field key takes those fields from any
    // source.
    if let Some(set_field) = kinds.iter().find_map(|kind| match kind.claim {
        AssetKindClaim::FieldKey(prefix, set_field) if field_key.starts_with(prefix) => {
            Some(set_field)
        }
        _ => None,
    }) {
        return set_field(service, state, document, asset_id, field_key, value);
    }

    // A `.acaciadata` carries a `type` header that selects its editor: a kind a
    // package claims routes to that package's field path, a harvested data
    // type to the data path. Materials, other files, and data files with no
    // known schema fall through to the material path, which produces the
    // appropriate not-editable error.
    if let Some(type_header) = document.type_header() {
        if let Some(set_field) = kinds.iter().find_map(|kind| match kind.claim {
            AssetKindClaim::TypeHeader(claims, set_field) if claims(&type_header) => {
                Some(set_field)
            }
            _ => None,
        }) {
            return set_field(service, state, document, asset_id, field_key, value);
        }
        if !is_material_type(&type_header) {
            let Some(schema) = data_type_schema(&document.project_dir, &type_header) else {
                // A data file whose type is not in the (possibly never-built)
                // manifest is not editable through the material path either;
                // give a data-specific error rather than "not a material".
                return Err(not_editable_data_asset(asset_id, &type_header));
            };
            return edit_data_document(
                service,
                state,
                document,
                &schema,
                None,
                format!("Edit data {asset_id}.{field_key}"),
                &[DataFieldEdit::Set {
                    path: field_key,
                    value,
                }],
            );
        }
    }

    set_project_material_field_journaled(service, state, document, asset_id, field_key, value)
}
