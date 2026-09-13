use acacia_editor::authoring_source::read_linked_stylesheet;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::InspectorRow;

use super::super::blank_inspector_row;
use acacia_editor::authoring_source::read_ui_document_source;

pub(super) fn ui_document_stylesheet_rows(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Vec<InspectorRow> {
    let Ok((source_file, markup)) = read_ui_document_source(&snapshot.project_path, asset) else {
        return Vec::new();
    };
    let source = acacia_editor::ui_document::ui_source(&markup);
    let hrefs = source.stylesheet_links();
    if hrefs.is_empty() {
        return Vec::new();
    }

    let mut rows = Vec::new();
    for href in hrefs {
        match read_linked_stylesheet(&snapshot.project_path, &source_file, href) {
            Ok(css) => {
                let rules = acacia_editor::ui_document::stylesheet_rules(&css);
                rows.push(ui_stylesheet_header_row(asset, href, rules.len()));
                if rules.is_empty() {
                    rows.push(ui_stylesheet_note_row(
                        asset,
                        href,
                        "Rules",
                        "No editable selector rules.",
                    ));
                    continue;
                }
                for rule in rules {
                    rows.push(ui_stylesheet_field_row(
                        asset,
                        href,
                        "Selector",
                        &format!("selector:{}", rule.index),
                        &rule.selector,
                    ));
                    for declaration in rule.declarations {
                        rows.push(ui_stylesheet_field_row(
                            asset,
                            href,
                            &declaration.property,
                            &format!("decl:{}:{}", rule.index, declaration.index),
                            &declaration.value,
                        ));
                    }
                }
            }
            Err(message) => {
                rows.push(ui_stylesheet_error_row(asset, href, &message));
            }
        }
    }
    rows
}

pub(super) fn ui_stylesheet_header_row(
    asset: &AssetEntry,
    href: &str,
    rule_count: usize,
) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("Stylesheet");
    row.name = SharedString::from(href);
    row.value = SharedString::from(format!("{rule_count} rules"));
    row.raw_value = SharedString::from(asset.id.as_str());
    row.component = SharedString::from(href);
    row
}

pub(super) fn ui_stylesheet_field_row(
    asset: &AssetEntry,
    href: &str,
    name: &str,
    field: &str,
    value: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("ui-stylesheet-field");
    row.group = SharedString::from(format!("Stylesheet: {href}"));
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.editable = true;
    row.field_key = SharedString::from(field);
    row.component = SharedString::from(href);
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}

pub(super) fn ui_stylesheet_note_row(
    asset: &AssetEntry,
    href: &str,
    name: &str,
    value: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from(format!("Stylesheet: {href}"));
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.raw_value = SharedString::from(asset.id.as_str());
    row.component = SharedString::from(href);
    row
}

pub(super) fn ui_stylesheet_error_row(
    asset: &AssetEntry,
    href: &str,
    message: &str,
) -> InspectorRow {
    let mut row = ui_stylesheet_note_row(asset, href, "Error", message);
    row.is_modified = true;
    row
}
