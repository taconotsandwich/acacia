use std::collections::HashMap;
use std::path::Path;

use crate::state::{AssetEntry, EditorPanelSnapshot};
use crate::theme::Rgba8;
use crate::ui_style_properties::{
    ui_style_authoring_field, UiEditorControl, UiStyleAuthoringField,
};

use crate::presentation::inspector::InspectorRow;

use super::style_specs::UI_STYLE_GROUPS;
use super::UiDocumentStyleSource;
use crate::authoring_source::read_linked_stylesheet;
use crate::presentation::inspector::{blank_inspector_row, parse_swatch_color};

pub(super) fn ui_document_style_sources(
    snapshot: &EditorPanelSnapshot,
    source_file: &Path,
    markup: &str,
    source: &crate::ui_document::UiSourceDocument,
) -> Result<Vec<UiDocumentStyleSource>, String> {
    let mut sources = crate::ui_document::embedded_style_blocks(markup)
        .into_iter()
        .map(|block| UiDocumentStyleSource {
            kind: crate::ui_document::UiStyleSourceKind::EmbeddedStyle,
            key: format!("style:{}", block.index),
            css: block.css,
        })
        .collect::<Vec<_>>();

    for href in source.stylesheet_links() {
        let css = read_linked_stylesheet(&snapshot.project_path, source_file, href)?;
        sources.push(UiDocumentStyleSource {
            kind: crate::ui_document::UiStyleSourceKind::LinkedStylesheet,
            key: href.to_string(),
            css,
        });
    }

    Ok(sources)
}

pub(super) fn ui_document_style_property_rows(
    asset: &AssetEntry,
    source: &crate::ui_document::UiSourceDocument,
    selected: &crate::ui_document::UiDocumentOutlineRow,
    sources: &[UiDocumentStyleSource],
) -> Vec<InspectorRow> {
    let source_refs = sources
        .iter()
        .map(|source| crate::ui_document::UiStylesheetSource {
            kind: source.kind,
            key: source.key.as_str(),
            css: source.css.as_str(),
        })
        .collect::<Vec<_>>();
    let resolved = match crate::ui_document::resolve_element_style_properties(
        source,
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
        crate::ui_document::css_selector_for_element(source, selected.id.as_str()).ok();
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
                    crate::ui_document::UiStyleSourceKind::Inline => "Inline",
                    crate::ui_document::UiStyleSourceKind::EmbeddedStyle => "Embedded",
                    crate::ui_document::UiStyleSourceKind::LinkedStylesheet => "Linked",
                },
                &source.key,
            ));
        }
    }

    rows
}

fn ui_style_section_row(title: &str, summary: &str) -> InspectorRow {
    let mut row = blank_inspector_row("ui-style-section");
    row.group = String::from("UI Style");
    row.name = String::from(title);
    row.value = String::from(summary);
    row
}

fn ui_style_property_row(
    asset: &AssetEntry,
    selected: &crate::ui_document::UiDocumentOutlineRow,
    group: &str,
    field: &UiStyleAuthoringField,
    resolved: Option<&crate::ui_document::UiResolvedStyleProperty>,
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
    row.group = String::from(group);
    row.name = String::from(field.label());
    row.value = String::from(resolved.map(|style| style.value.as_str()).unwrap_or(""));
    row.editable = resolved.is_some() || add_selector.is_some();
    row.field_key = String::from(field.css_name());
    row.component = String::from(selected.id.as_str());
    row.raw_value = String::from(asset.id.as_str());
    row.value_y = String::from(
        resolved
            .map(ui_style_source_label)
            .or_else(|| add_selector.map(|selector| format!("New rule {selector}")))
            .unwrap_or_else(|| "Needs id".to_string()),
    );
    match field.control() {
        UiEditorControl::Keyword => {
            let keywords = field.keywords();
            row.variants = keywords
                .iter()
                .map(|keyword| String::from(*keyword))
                .collect();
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
    selected: &crate::ui_document::UiDocumentOutlineRow,
    name: &str,
    value: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = String::from("CSS Source");
    row.name = String::from(name);
    row.value = String::from(value);
    row.component = String::from(selected.id.as_str());
    row.raw_value = String::from(asset.id.as_str());
    row
}

fn ui_style_error_row(
    asset: &AssetEntry,
    selected: &crate::ui_document::UiDocumentOutlineRow,
    message: &str,
) -> InspectorRow {
    let mut row = ui_style_note_row(asset, selected, "Error", message);
    row.is_modified = true;
    row
}

fn ui_style_source_label(style: &crate::ui_document::UiResolvedStyleProperty) -> String {
    match style.source_kind {
        crate::ui_document::UiStyleSourceKind::Inline => "Inline style".to_string(),
        crate::ui_document::UiStyleSourceKind::EmbeddedStyle
        | crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
            format!("{} {}", style.source_key, style.selector)
        }
    }
}

pub fn css_swatch_color(value: &str) -> Rgba8 {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return css_hex_swatch_color(hex);
    }
    match value.to_ascii_lowercase().as_str() {
        "black" => Rgba8::new(0, 0, 0, 255),
        "white" => Rgba8::new(255, 255, 255, 255),
        "red" => Rgba8::new(255, 0, 0, 255),
        "green" => Rgba8::new(0, 128, 0, 255),
        "blue" => Rgba8::new(0, 0, 255, 255),
        "transparent" => Rgba8::new(0, 0, 0, 0),
        _ => parse_swatch_color(value),
    }
}

fn css_hex_swatch_color(hex: &str) -> Rgba8 {
    let expanded = match hex.len() {
        3 | 4 => hex
            .chars()
            .flat_map(|channel| [channel, channel])
            .collect::<String>(),
        6 | 8 => hex.to_string(),
        _ => return Rgba8::new(0, 0, 0, 0),
    };
    let parsed = match u32::from_str_radix(&expanded, 16) {
        Ok(parsed) => parsed,
        Err(_) => return Rgba8::new(0, 0, 0, 0),
    };
    match expanded.len() {
        6 => Rgba8::new(
            ((parsed >> 16) & 0xff) as u8,
            ((parsed >> 8) & 0xff) as u8,
            (parsed & 0xff) as u8,
            255,
        ),
        8 => Rgba8::new(
            ((parsed >> 24) & 0xff) as u8,
            ((parsed >> 16) & 0xff) as u8,
            ((parsed >> 8) & 0xff) as u8,
            (parsed & 0xff) as u8,
        ),
        _ => Rgba8::new(0, 0, 0, 0),
    }
}
