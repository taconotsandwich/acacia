use std::collections::HashSet;

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::HierarchyRow;

use super::super::{id_set, vec_model, PanelSurfaces};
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
                &id_set(&structure.get_asset_structure_collapsed()),
                structure.get_asset_structure_filter().as_str(),
            );
            structure.set_asset_structure_rows(vec_model(rows));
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

fn selected_ui_structure_row(
    outline: &[acacia_editor::ui_document::UiDocumentOutlineRow],
    requested_asset_id: &str,
    asset_id: &str,
    requested_element_id: &str,
) -> String {
    if requested_asset_id == asset_id && outline.iter().any(|row| row.id == requested_element_id) {
        return requested_element_id.to_string();
    }
    String::new()
}

pub fn flatten_ui_structure(
    outline: &[acacia_editor::ui_document::UiDocumentOutlineRow],
    selected_element_id: &str,
    collapsed: &HashSet<String>,
    filter: &str,
) -> Vec<HierarchyRow> {
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();

    if !filter.is_empty() {
        for outline_row in outline {
            if !ui_document_outline_matches(outline_row, filter.as_str()) {
                continue;
            }
            let row_index = rows.len() as i32;
            rows.push(ui_structure_row(
                outline_row,
                selected_element_id,
                0,
                true,
                row_index,
            ));
        }
        return rows;
    }

    let mut hidden_depth: Option<i32> = None;
    for outline_row in outline {
        if hidden_depth.is_some_and(|depth| outline_row.depth > depth) {
            continue;
        }
        if hidden_depth.is_some_and(|depth| outline_row.depth <= depth) {
            hidden_depth = None;
        }

        let expanded = !collapsed.contains(&outline_row.id);
        let row_index = rows.len() as i32;
        rows.push(ui_structure_row(
            outline_row,
            selected_element_id,
            outline_row.depth,
            expanded,
            row_index,
        ));
        if outline_row.has_children && !expanded {
            hidden_depth = Some(outline_row.depth);
        }
    }
    rows
}

fn ui_document_outline_matches(
    row: &acacia_editor::ui_document::UiDocumentOutlineRow,
    filter: &str,
) -> bool {
    row.label.to_lowercase().contains(filter)
        || row.text.to_lowercase().contains(filter)
        || row.tag.to_lowercase().contains(filter)
        || row.classes.to_lowercase().contains(filter)
}

fn ui_structure_row(
    outline: &acacia_editor::ui_document::UiDocumentOutlineRow,
    selected_element_id: &str,
    depth: i32,
    expanded: bool,
    index: i32,
) -> HierarchyRow {
    HierarchyRow {
        id: SharedString::from(outline.id.as_str()),
        name: SharedString::from(outline.label.as_str()),
        depth,
        selected: outline.id == selected_element_id,
        index,
        has_children: outline.has_children,
        expanded,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: SharedString::new(),
        // Not a world node; the row-icon glyph is world-hierarchy-only (falls
        // back to the generic document glyph).
        icon_token: SharedString::new(),
    }
}
