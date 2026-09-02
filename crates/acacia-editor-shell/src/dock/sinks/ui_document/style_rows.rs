use std::collections::HashMap;
use std::path::Path;

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use acacia_editor::ui_style_properties::{
    ui_style_authoring_field, UiEditorControl, UiStyleAuthoringField,
};
use slint::{Color, SharedString};

use crate::InspectorRow;

use super::super::{blank_inspector_row, parse_swatch_color, vec_model};
use super::linked_stylesheet::read_linked_stylesheet;
use super::style_specs::UI_STYLE_GROUPS;
use super::UiDocumentStyleSource;

pub(super) fn ui_document_style_sources(
    snapshot: &EditorPanelSnapshot,
    source_file: &Path,
    markup: &str,
) -> Result<Vec<UiDocumentStyleSource>, String> {
    let mut sources = acacia_editor::ui_document::embedded_style_blocks(markup)
        .into_iter()
        .map(|block| UiDocumentStyleSource {
            kind: acacia_editor::ui_document::UiStyleSourceKind::EmbeddedStyle,
            key: format!("style:{}", block.index),
            css: block.css,
        })
        .collect::<Vec<_>>();

    let hrefs = acacia_editor::ui_document::linked_stylesheet_hrefs(markup)
        .map_err(|err| err.to_string())?;
    for href in hrefs {
        let css = read_linked_stylesheet(&snapshot.project_path, source_file, &href)?;
        sources.push(UiDocumentStyleSource {
            kind: acacia_editor::ui_document::UiStyleSourceKind::LinkedStylesheet,
            key: href,
            css,
        });
    }

    Ok(sources)
}

pub(super) fn ui_document_style_property_rows(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
    source_file: &Path,
    markup: &str,
    root: &acacia_editor::ui_document::UiDocumentElement,
    selected: &acacia_editor::ui_document::UiDocumentOutlineRow,
) -> Vec<InspectorRow> {
    let sources = match ui_document_style_sources(snapshot, source_file, markup) {
        Ok(sources) => sources,
        Err(message) => return vec![ui_style_error_row(asset, selected, &message)],
    };
    let source_refs = sources
        .iter()
        .map(|source| acacia_editor::ui_document::UiStylesheetSource {
            kind: source.kind,
            key: source.key.as_str(),
            css: source.css.as_str(),
        })
        .collect::<Vec<_>>();
    let resolved = match acacia_editor::ui_document::resolve_element_style_properties(
        root,
        selected.id.as_str(),
        &source_refs,
    ) {
        Ok(properties) => properties,
        Err(err) => return vec![ui_style_error_row(asset, selected, &err.to_string())],
    };
    let by_property = resolved
        .into_iter()
        .map(|property| (property.property.clone(), property))
        .collect::<HashMap<_, _>>();
    let add_selector =
        acacia_editor::ui_document::css_selector_for_element(root, selected.id.as_str()).ok();
    let mut rows = Vec::new();

    for group in UI_STYLE_GROUPS {
        rows.push(ui_style_section_row(group.title, group.summary));
        for css_name in group.properties {
            let field = ui_style_authoring_field(css_name).unwrap_or_else(|| {
                panic!("the inspector offers `{css_name}`, which the engine must implement")
            });
            rows.push(ui_style_property_row(
                asset,
                selected,
                group.title,
                &field,
                by_property.get(field.css_name()),
                add_selector.as_deref(),
            ));
        }
    }

    rows.push(ui_style_section_row("CSS Source", "Advanced"));
    rows.push(ui_style_note_row(
        asset,
        selected,
        "Target Rule",
        add_selector
            .as_deref()
            .unwrap_or("Add an id attribute before creating new style properties."),
    ));
    if sources.is_empty() {
        rows.push(ui_style_note_row(
            asset,
            selected,
            "Stylesheets",
            "No embedded or linked CSS. New properties will create an embedded style block.",
        ));
    } else {
        for source in sources {
            rows.push(ui_style_note_row(
                asset,
                selected,
                match source.kind {
                    acacia_editor::ui_document::UiStyleSourceKind::Inline => "Inline",
                    acacia_editor::ui_document::UiStyleSourceKind::EmbeddedStyle => "Embedded",
                    acacia_editor::ui_document::UiStyleSourceKind::LinkedStylesheet => "Linked",
                },
                &source.key,
            ));
        }
    }

    rows
}

fn ui_style_section_row(title: &str, summary: &str) -> InspectorRow {
    let mut row = blank_inspector_row("ui-style-section");
    row.group = SharedString::from("UI Style");
    row.name = SharedString::from(title);
    row.value = SharedString::from(summary);
    row
}

fn ui_style_property_row(
    asset: &AssetEntry,
    selected: &acacia_editor::ui_document::UiDocumentOutlineRow,
    group: &str,
    field: &UiStyleAuthoringField,
    resolved: Option<&acacia_editor::ui_document::UiResolvedStyleProperty>,
    add_selector: Option<&str>,
) -> InspectorRow {
    let mut row = blank_inspector_row(match field.control() {
        UiEditorControl::Keyword => "ui-style-enum",
        UiEditorControl::Color => "ui-style-color",
        UiEditorControl::Length
        | UiEditorControl::Number { .. }
        | UiEditorControl::Integer
        | UiEditorControl::Text => "ui-style-text",
    });
    row.group = SharedString::from(group);
    row.name = SharedString::from(field.label());
    row.value = SharedString::from(resolved.map(|style| style.value.as_str()).unwrap_or(""));
    row.editable = resolved.is_some() || add_selector.is_some();
    row.field_key = SharedString::from(field.css_name());
    row.component = SharedString::from(selected.id.as_str());
    row.raw_value = SharedString::from(asset.id.as_str());
    row.value_y = SharedString::from(
        resolved
            .map(ui_style_source_label)
            .or_else(|| add_selector.map(|selector| format!("New rule {selector}")))
            .unwrap_or_else(|| "Needs id".to_string()),
    );
    match field.control() {
        UiEditorControl::Keyword => {
            let keywords = field.keywords();
            row.variants = vec_model(
                keywords
                    .iter()
                    .map(|keyword| SharedString::from(*keyword))
                    .collect(),
            );
            row.selected_index = keywords
                .iter()
                .position(|keyword| *keyword == row.value.as_str())
                .map(|index| index as i32)
                .unwrap_or(-1);
        }
        UiEditorControl::Color => {
            row.swatch_color = css_swatch_color(row.value.as_str());
        }
        UiEditorControl::Length
        | UiEditorControl::Number { .. }
        | UiEditorControl::Integer
        | UiEditorControl::Text => {}
    }
    row
}

fn ui_style_note_row(
    asset: &AssetEntry,
    selected: &acacia_editor::ui_document::UiDocumentOutlineRow,
    name: &str,
    value: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("CSS Source");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.component = SharedString::from(selected.id.as_str());
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}

fn ui_style_error_row(
    asset: &AssetEntry,
    selected: &acacia_editor::ui_document::UiDocumentOutlineRow,
    message: &str,
) -> InspectorRow {
    let mut row = ui_style_note_row(asset, selected, "Error", message);
    row.is_modified = true;
    row
}

fn ui_style_source_label(style: &acacia_editor::ui_document::UiResolvedStyleProperty) -> String {
    match style.source_kind {
        acacia_editor::ui_document::UiStyleSourceKind::Inline => "Inline style".to_string(),
        acacia_editor::ui_document::UiStyleSourceKind::EmbeddedStyle
        | acacia_editor::ui_document::UiStyleSourceKind::LinkedStylesheet => {
            format!("{} {}", style.source_key, style.selector)
        }
    }
}

pub fn css_swatch_color(value: &str) -> Color {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return css_hex_swatch_color(hex);
    }
    match value.to_ascii_lowercase().as_str() {
        "black" => Color::from_argb_u8(255, 0, 0, 0),
        "white" => Color::from_argb_u8(255, 255, 255, 255),
        "red" => Color::from_argb_u8(255, 255, 0, 0),
        "green" => Color::from_argb_u8(255, 0, 128, 0),
        "blue" => Color::from_argb_u8(255, 0, 0, 255),
        "transparent" => Color::from_argb_u8(0, 0, 0, 0),
        _ => parse_swatch_color(value),
    }
}

fn css_hex_swatch_color(hex: &str) -> Color {
    let expanded = match hex.len() {
        3 | 4 => hex
            .chars()
            .flat_map(|channel| [channel, channel])
            .collect::<String>(),
        6 | 8 => hex.to_string(),
        _ => return Color::from_argb_u8(0, 0, 0, 0),
    };
    let parsed = match u32::from_str_radix(&expanded, 16) {
        Ok(parsed) => parsed,
        Err(_) => return Color::from_argb_u8(0, 0, 0, 0),
    };
    match expanded.len() {
        6 => Color::from_argb_u8(
            255,
            ((parsed >> 16) & 0xff) as u8,
            ((parsed >> 8) & 0xff) as u8,
            (parsed & 0xff) as u8,
        ),
        8 => Color::from_argb_u8(
            (parsed & 0xff) as u8,
            ((parsed >> 24) & 0xff) as u8,
            ((parsed >> 16) & 0xff) as u8,
            ((parsed >> 8) & 0xff) as u8,
        ),
        _ => Color::from_argb_u8(0, 0, 0, 0),
    }
}
