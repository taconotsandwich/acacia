use acacia_editor::state::EditorPanelSnapshot;

use crate::InspectorRow;

#[path = "ui_document/style_specs.rs"]
mod style_specs;

#[path = "ui_document/linked_stylesheet.rs"]
mod linked_stylesheet;
#[path = "ui_document/outline.rs"]
mod outline;
#[path = "ui_document/style_rows.rs"]
mod style_rows;

pub(super) use outline::{
    is_ui_document_asset, read_ui_document_outline, ui_document_error_row,
    ui_document_prepare_authoring_row, ui_document_target_asset,
};
#[allow(unused_imports)]
pub(super) use style_rows::css_swatch_color;

use linked_stylesheet::ui_document_stylesheet_rows;
use outline::ui_document_element_detail_rows;
use outline::{
    read_ui_document_source, selected_ui_element, ui_document_element_row, ui_document_header_row,
};
use style_rows::ui_document_style_property_rows;

#[derive(Debug)]
pub(super) struct UiDocumentRows {
    pub(super) selected_asset_id: String,
    pub(super) selected_asset_name: String,
    pub(super) selected_asset_path: String,
    pub(super) selected_element_id: String,
    pub(super) selected_element_label: String,
    pub(super) focused_element: bool,
    pub(super) rows: Vec<InspectorRow>,
}

#[derive(Debug)]
pub(super) struct UiElementInspectorTarget {
    pub(super) name: String,
    pub(super) source: String,
}

impl From<&UiDocumentRows> for UiElementInspectorTarget {
    fn from(rows: &UiDocumentRows) -> Self {
        let source = if rows.selected_asset_path.is_empty() {
            format!("UI Document: {}", rows.selected_asset_name)
        } else {
            rows.selected_asset_path.clone()
        };
        Self {
            name: rows.selected_element_label.clone(),
            source,
        }
    }
}

#[derive(Debug)]
struct UiDocumentStyleSource {
    kind: acacia_editor::ui_document::UiStyleSourceKind,
    key: String,
    css: String,
}

pub(super) fn ui_document_inspector_rows(
    snapshot: &EditorPanelSnapshot,
    requested_asset_id: &str,
    requested_element_id: &str,
    collapsed: bool,
) -> Option<UiDocumentRows> {
    let asset = ui_document_target_asset(snapshot)?;
    let mut rows = vec![ui_document_header_row(asset, collapsed)];
    let mut selected_element_id = String::new();
    let mut selected_element_label = String::new();
    let mut focused_element = false;

    if !collapsed {
        match read_ui_document_source(snapshot, asset) {
            Ok((source_file, markup)) => {
                match acacia_editor::ui_document::parse_ui_document(&markup) {
                    Ok(root) => {
                        let outline = acacia_editor::ui_document::outline_rows(&root);
                        if let Some(selected) = selected_ui_element(
                            &outline,
                            asset.id.as_str(),
                            requested_asset_id,
                            requested_element_id,
                        ) {
                            selected_element_id = selected.id.clone();
                            selected_element_label = selected.label.clone();
                            focused_element = requested_asset_id == asset.id
                                && !requested_element_id.trim().is_empty()
                                && selected.id == requested_element_id;
                            let detail_rows = ui_document_element_detail_rows(asset, selected);
                            let style_rows = ui_document_style_property_rows(
                                snapshot,
                                asset,
                                &source_file,
                                &markup,
                                &root,
                                selected,
                            );
                            let outline_rows = outline
                                .iter()
                                .map(|row| {
                                    ui_document_element_row(asset, row, selected.id.as_str())
                                })
                                .collect::<Vec<_>>();
                            if focused_element {
                                rows.extend(detail_rows);
                                rows.extend(style_rows);
                                rows.extend(outline_rows);
                            } else {
                                rows.extend(outline_rows);
                                rows.extend(detail_rows);
                                rows.extend(style_rows);
                            }
                        } else {
                            rows.push(ui_document_error_row(
                                "UI document contains no authored elements.",
                            ));
                        }
                    }
                    Err(err) => {
                        let message = err.to_string();
                        rows.push(ui_document_error_row(&message));
                        if message.contains("missing required data-acacia-id") {
                            rows.push(ui_document_prepare_authoring_row(asset));
                        }
                    }
                }
            }
            Err(message) => {
                rows.push(ui_document_error_row(&message));
                if message.contains("missing required data-acacia-id") {
                    rows.push(ui_document_prepare_authoring_row(asset));
                }
            }
        }
        rows.extend(ui_document_stylesheet_rows(snapshot, asset));
    }

    Some(UiDocumentRows {
        selected_asset_id: asset.id.clone(),
        selected_asset_name: asset.name.clone(),
        selected_asset_path: asset.path.clone(),
        selected_element_id,
        selected_element_label,
        focused_element,
        rows,
    })
}

#[cfg(test)]
#[path = "../../tests/dock/sinks/ui_document/mod.rs"]
mod tests;
