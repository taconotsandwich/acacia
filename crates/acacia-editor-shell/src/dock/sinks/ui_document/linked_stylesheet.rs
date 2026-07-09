use std::path::{Path, PathBuf};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::SharedString;

use crate::InspectorRow;

use super::super::blank_inspector_row;
use super::outline::read_ui_document_source;

pub(super) fn ui_document_stylesheet_rows(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Vec<InspectorRow> {
    let Ok((source_file, markup)) = read_ui_document_source(snapshot, asset) else {
        return Vec::new();
    };
    let hrefs = match acacia_editor::ui_document::linked_stylesheet_hrefs(&markup) {
        Ok(hrefs) => hrefs,
        Err(err) => {
            return vec![ui_stylesheet_error_row(
                asset,
                "Stylesheet",
                &err.to_string(),
            )];
        }
    };
    if hrefs.is_empty() {
        return Vec::new();
    }

    let mut rows = Vec::new();
    for href in hrefs {
        match read_linked_stylesheet(&snapshot.project_path, &source_file, &href) {
            Ok(css) => {
                let rules = acacia_editor::ui_document::stylesheet_rules(&css);
                rows.push(ui_stylesheet_header_row(asset, &href, rules.len()));
                if rules.is_empty() {
                    rows.push(ui_stylesheet_note_row(
                        asset,
                        &href,
                        "Rules",
                        "No editable selector rules.",
                    ));
                    continue;
                }
                for rule in rules {
                    rows.push(ui_stylesheet_field_row(
                        asset,
                        &href,
                        "Selector",
                        &format!("selector:{}", rule.index),
                        &rule.selector,
                    ));
                    for declaration in rule.declarations {
                        rows.push(ui_stylesheet_field_row(
                            asset,
                            &href,
                            &declaration.property,
                            &format!("decl:{}:{}", rule.index, declaration.index),
                            &declaration.value,
                        ));
                    }
                }
            }
            Err(message) => {
                rows.push(ui_stylesheet_error_row(asset, &href, &message));
            }
        }
    }
    rows
}

pub(super) fn read_linked_stylesheet(
    project_path: &str,
    ui_document_file: &Path,
    href: &str,
) -> Result<String, String> {
    let stylesheet_file = resolve_linked_stylesheet_file(project_path, ui_document_file, href)?;
    std::fs::read_to_string(&stylesheet_file)
        .map_err(|err| format!("Failed to read {}: {err}", stylesheet_file.display()))
}

pub(super) fn resolve_linked_stylesheet_file(
    project_path: &str,
    ui_document_file: &Path,
    href: &str,
) -> Result<PathBuf, String> {
    let href = href.trim();
    let href_path = Path::new(href);
    let extension = href_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if href.is_empty()
        || href.contains("://")
        || href.contains('?')
        || href.contains('#')
        || !href_path.is_relative()
        || extension.to_ascii_lowercase() != "css"
    {
        return Err("Only project-local relative .css stylesheet hrefs are editable.".to_string());
    }

    let project_dir = Path::new(project_path);
    let document_dir = ui_document_file.parent().unwrap_or(project_dir);
    let candidate = document_dir.join(href_path);
    if !candidate.is_file() {
        return Err(format!("Stylesheet file '{href}' was not found."));
    }
    let project_root = project_dir
        .canonicalize()
        .map_err(|err| format!("Failed to resolve project path: {err}"))?;
    let canonical = candidate
        .canonicalize()
        .map_err(|err| format!("Failed to resolve stylesheet '{href}': {err}"))?;
    if !canonical.starts_with(project_root) {
        return Err("Stylesheet href must stay inside the project.".to_string());
    }
    Ok(candidate)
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
