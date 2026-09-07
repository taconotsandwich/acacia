use std::path::{Path, PathBuf};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::InspectorRow;

use super::super::asset_structure::selected_asset;
use super::super::blank_inspector_row;

pub fn ui_document_target_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    if let Some(asset) = selected_asset(snapshot).filter(|asset| is_ui_document_asset(asset)) {
        return Some(asset);
    }

    match snapshot.inspector_target_type.as_str() {
        "asset" => snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.inspector_target_id && is_ui_document_asset(asset)),
        "node" => {
            let node = snapshot
                .nodes
                .iter()
                .find(|node| node.id == snapshot.inspector_target_id)?;
            let document_id = node
                .components
                .get("UICanvas")
                .and_then(acacia_binary::Value::as_table)
                .and_then(|table| table.get("Document"))
                .and_then(acacia_binary::Value::as_str)
                .filter(|value| !value.trim().is_empty())?;
            snapshot
                .assets
                .iter()
                .find(|asset| asset.id == document_id && is_ui_document_asset(asset))
        }
        _ => None,
    }
}

pub fn is_ui_document_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.compileduidocument"
        || ui_document_source_path(&asset.path).is_some()
}

pub(super) fn ui_document_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "html" | "htm").then(|| source.to_string())
}

pub fn read_ui_document_outline(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Vec<acacia_editor::ui_document::UiDocumentOutlineRow>, String> {
    let (_source_file, markup) = read_ui_document_source(snapshot, asset)?;
    let source = acacia_editor::ui_document::ui_source(&markup);
    Ok(acacia_editor::ui_document::outline_rows(&source))
}

pub(super) fn read_ui_document_source(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), String> {
    let source = ui_document_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a UIDocument source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("UI document source '{source}' was not found."))?;
    let markup = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    Ok((source_file, markup))
}

pub(super) fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

/// The element the inspector edits. Only an element carrying an authoring
/// identity can be selected: every edit names the element by that id, so an
/// element without one is shown in the outline but cannot be the target.
pub(super) fn selected_ui_element<'a>(
    outline: &'a [acacia_editor::ui_document::UiDocumentOutlineRow],
    asset_id: &str,
    requested_asset_id: &str,
    requested_element_id: &str,
) -> Option<&'a acacia_editor::ui_document::UiDocumentOutlineRow> {
    let mut identified = outline.iter().filter(|row| !row.id.is_empty());
    if requested_asset_id == asset_id {
        if let Some(row) = identified
            .clone()
            .find(|row| row.id == requested_element_id)
        {
            return Some(row);
        }
    }
    identified.next()
}

/// What the inspector says when an authored element carries no identity. The
/// wording carries the attribute name so the row renders as the authoring-ids
/// prompt rather than a bare error.
pub(super) const MISSING_AUTHORING_IDS: &str =
    "An authored element is missing required data-acacia-id.";

pub(super) fn ui_document_header_row(asset: &AssetEntry, collapsed: bool) -> InspectorRow {
    let mut row = blank_inspector_row("ui-section-header");
    row.group = SharedString::from("Asset Structure");
    row.value = SharedString::from(asset.name.as_str());
    row.field_key = SharedString::from(asset.id.as_str());
    row.component = SharedString::from("__ui-document");
    row.collapsed = collapsed;
    row
}

pub(super) fn ui_document_element_row(
    asset: &AssetEntry,
    outline: &acacia_editor::ui_document::UiDocumentOutlineRow,
    selected_element_id: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("ui-element");
    row.group = SharedString::from("Asset Structure");
    row.name = SharedString::from(outline.label.as_str());
    row.value = SharedString::from(outline.text.as_str());
    row.field_key = SharedString::from(outline.id.as_str());
    row.raw_value = SharedString::from(asset.id.as_str());
    row.value_x = SharedString::from(outline.tag.as_str());
    row.value_y = SharedString::from(outline.classes.as_str());
    row.value_z = SharedString::from(outline.inline_style.as_str());
    row.array_index = outline.depth;
    row.fixed_size = outline.has_children;
    row.is_modified = outline.id == selected_element_id;
    row
}

pub(super) fn ui_document_element_detail_rows(
    asset: &AssetEntry,
    selected: &acacia_editor::ui_document::UiDocumentOutlineRow,
) -> Vec<InspectorRow> {
    vec![
        ui_document_detail_row(asset, selected, "Tag", "tag", selected.tag.as_str(), false),
        ui_document_detail_row(
            asset,
            selected,
            "Text",
            "text",
            selected.text.as_str(),
            true,
        ),
        ui_document_detail_row(
            asset,
            selected,
            "Classes",
            "class",
            selected.classes.as_str(),
            true,
        ),
        ui_document_detail_row(
            asset,
            selected,
            "Inline Style",
            "style",
            selected.inline_style.as_str(),
            true,
        ),
    ]
}

pub(super) fn ui_document_detail_row(
    asset: &AssetEntry,
    selected: &acacia_editor::ui_document::UiDocumentOutlineRow,
    name: &str,
    field: &str,
    value: &str,
    editable: bool,
) -> InspectorRow {
    let mut row = blank_inspector_row(if editable { "ui-element-field" } else { "none" });
    row.group = SharedString::from("UI Element");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.editable = editable;
    row.field_key = SharedString::from(field);
    row.component = SharedString::from(selected.id.as_str());
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}

pub fn ui_document_error_row(message: &str) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("Asset Structure");
    if message.contains("missing required data-acacia-id") {
        row.name = SharedString::from("Authoring IDs required");
        row.value = SharedString::from(
            "Add data-acacia-id to authored HTML elements before editing this hierarchy.",
        );
    } else {
        row.name = SharedString::from("Error");
        row.value = SharedString::from(message);
    }
    row
}

pub fn ui_document_prepare_authoring_row(asset: &AssetEntry) -> InspectorRow {
    let mut row = blank_inspector_row("ui-authoring-action-row");
    row.group = SharedString::from("Asset Structure");
    row.name = SharedString::from("Authoring IDs");
    row.value = SharedString::from("Add Authoring IDs");
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}
