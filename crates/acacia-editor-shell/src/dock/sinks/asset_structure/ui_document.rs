use acacia_editor::presentation::asset_structure::ui_document::{
    flatten_ui_structure, selected_ui_structure_row,
};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::HierarchyRow;

use super::super::{vec_model, PanelSurfaces};
use acacia_editor::authoring_source::{is_ui_document_asset, read_ui_document_outline};

pub fn set_ui_document_structure(
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) {
    let structure = surfaces.asset_structure();
    let requested_asset_id = structure
        .get_asset_structure_selected_asset_id()
        .to_string();
    structure.set_asset_structure_selected_asset_id(SharedString::from(asset.id.as_str()));
    structure.set_asset_structure_target_name(SharedString::from(asset.name.as_str()));
    structure.set_asset_structure_kind(SharedString::from("UI Document"));

    match read_ui_document_outline(&snapshot.project_path, asset) {
        Ok(outline) => {
            structure.set_asset_structure_authorable(true);
            let selected = selected_ui_structure_row(
                &outline,
                requested_asset_id.as_str(),
                asset.id.as_str(),
                structure.get_asset_structure_selected_id().as_str(),
            );
            structure.set_asset_structure_selected_id(SharedString::from(selected.as_str()));
            surfaces
                .bridge()
                .set_ui_document_selected_asset_id(SharedString::from(asset.id.as_str()));
            surfaces
                .bridge()
                .set_ui_document_selected_element_id(SharedString::from(selected.as_str()));
            // The selected element's current HTML `id`, seeding the outline's
            // inline id-rename field (empty when nothing is selected or the
            // element carries no `id`).
            let selected_html_id = outline
                .iter()
                .find(|row| row.id == selected)
                .map(|row| row.html_id.clone())
                .unwrap_or_default();
            structure.set_asset_structure_selected_html_id(SharedString::from(
                selected_html_id.as_str(),
            ));
            let rows = flatten_ui_structure(
                &outline,
                selected.as_str(),
                &snapshot.presentation.asset_structure.collapsed,
                &snapshot.presentation.asset_structure.filter,
            );
            structure
                .set_asset_structure_rows(vec_model(rows.into_iter().map(Into::into).collect()));
            structure.set_asset_structure_status(SharedString::from(if outline.is_empty() {
                "UI document contains no authored elements."
            } else {
                ""
            }));
        }
        Err(message) => {
            structure.set_asset_structure_rows(vec_model(Vec::<HierarchyRow>::new()));
            structure.set_asset_structure_selected_id(SharedString::new());
            structure.set_asset_structure_selected_html_id(SharedString::new());
            structure.set_asset_structure_authorable(false);
            structure.set_asset_structure_status(SharedString::from(message.as_str()));
        }
    }
}

pub fn is_ui_document_asset_cfg(asset: &AssetEntry) -> bool {
    is_ui_document_asset(asset)
}
