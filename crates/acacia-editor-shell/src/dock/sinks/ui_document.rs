use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use slint::{Color, SharedString};

use crate::InspectorRow;

use super::asset_structure::selected_asset;
use super::{blank_inspector_row, parse_swatch_color, vec_model};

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

#[derive(Clone, Copy)]
enum UiStyleEditor {
    Text,
    Enum(&'static [&'static str]),
    Color,
}

#[derive(Clone, Copy)]
struct UiStylePropertySpec {
    label: &'static str,
    property: &'static str,
    editor: UiStyleEditor,
}

#[derive(Clone, Copy)]
struct UiStyleGroupSpec {
    title: &'static str,
    summary: &'static str,
    properties: &'static [UiStylePropertySpec],
}

const UI_DISPLAY_VARIANTS: &[&str] = &["block", "flex", "grid", "none"];
const UI_POSITION_VARIANTS: &[&str] = &["static", "relative", "absolute"];
const UI_FLEX_DIRECTION_VARIANTS: &[&str] = &["row", "column", "row-reverse", "column-reverse"];
const UI_FLEX_WRAP_VARIANTS: &[&str] = &["nowrap", "wrap", "wrap-reverse"];
const UI_JUSTIFY_VARIANTS: &[&str] = &[
    "flex-start",
    "flex-end",
    "center",
    "space-between",
    "space-around",
    "space-evenly",
];
const UI_ALIGN_VARIANTS: &[&str] = &["flex-start", "flex-end", "center", "stretch", "baseline"];
const UI_TEXT_ALIGN_VARIANTS: &[&str] = &["left", "center", "right", "justify"];
const UI_POINTER_EVENTS_VARIANTS: &[&str] = &["auto", "none"];
const UI_CURSOR_VARIANTS: &[&str] = &[
    "default",
    "pointer",
    "text",
    "grab",
    "grabbing",
    "not-allowed",
    "none",
];

const UI_LAYOUT_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Display",
        property: "display",
        editor: UiStyleEditor::Enum(UI_DISPLAY_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Position",
        property: "position",
        editor: UiStyleEditor::Enum(UI_POSITION_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Width",
        property: "width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Height",
        property: "height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Min Width",
        property: "min-width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Min Height",
        property: "min-height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Max Width",
        property: "max-width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Max Height",
        property: "max-height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Left",
        property: "left",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Top",
        property: "top",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Right",
        property: "right",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Bottom",
        property: "bottom",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Margin",
        property: "margin",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Padding",
        property: "padding",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Flex Direction",
        property: "flex-direction",
        editor: UiStyleEditor::Enum(UI_FLEX_DIRECTION_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Flex Wrap",
        property: "flex-wrap",
        editor: UiStyleEditor::Enum(UI_FLEX_WRAP_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Justify Content",
        property: "justify-content",
        editor: UiStyleEditor::Enum(UI_JUSTIFY_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Align Items",
        property: "align-items",
        editor: UiStyleEditor::Enum(UI_ALIGN_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Flex Grow",
        property: "flex-grow",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Flex Shrink",
        property: "flex-shrink",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Flex Basis",
        property: "flex-basis",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Gap",
        property: "gap",
        editor: UiStyleEditor::Text,
    },
];

const UI_VISUAL_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Color",
        property: "color",
        editor: UiStyleEditor::Color,
    },
    UiStylePropertySpec {
        label: "Background",
        property: "background-color",
        editor: UiStyleEditor::Color,
    },
    UiStylePropertySpec {
        label: "Background Image",
        property: "background-image",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Border Color",
        property: "border-color",
        editor: UiStyleEditor::Color,
    },
    UiStylePropertySpec {
        label: "Border Width",
        property: "border-width",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Border Radius",
        property: "border-radius",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Opacity",
        property: "opacity",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Box Shadow",
        property: "box-shadow",
        editor: UiStyleEditor::Text,
    },
];

const UI_TYPOGRAPHY_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Font Family",
        property: "font-family",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Font Size",
        property: "font-size",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Font Weight",
        property: "font-weight",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Line Height",
        property: "line-height",
        editor: UiStyleEditor::Text,
    },
    UiStylePropertySpec {
        label: "Text Align",
        property: "text-align",
        editor: UiStyleEditor::Enum(UI_TEXT_ALIGN_VARIANTS),
    },
];

const UI_INTERACTION_PROPERTIES: &[UiStylePropertySpec] = &[
    UiStylePropertySpec {
        label: "Pointer Events",
        property: "pointer-events",
        editor: UiStyleEditor::Enum(UI_POINTER_EVENTS_VARIANTS),
    },
    UiStylePropertySpec {
        label: "Cursor",
        property: "cursor",
        editor: UiStyleEditor::Enum(UI_CURSOR_VARIANTS),
    },
];

const UI_STYLE_GROUPS: &[UiStyleGroupSpec] = &[
    UiStyleGroupSpec {
        title: "Layout",
        summary: "Rect",
        properties: UI_LAYOUT_PROPERTIES,
    },
    UiStyleGroupSpec {
        title: "Visual",
        summary: "Graphic",
        properties: UI_VISUAL_PROPERTIES,
    },
    UiStyleGroupSpec {
        title: "Typography",
        summary: "Text",
        properties: UI_TYPOGRAPHY_PROPERTIES,
    },
    UiStyleGroupSpec {
        title: "Interaction",
        summary: "Input",
        properties: UI_INTERACTION_PROPERTIES,
    },
];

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

pub(super) fn ui_document_target_asset<'a>(
    snapshot: &'a EditorPanelSnapshot,
) -> Option<&'a AssetEntry> {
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
                .and_then(toml::Value::as_table)
                .and_then(|table| table.get("Document"))
                .and_then(toml::Value::as_str)
                .filter(|value| !value.trim().is_empty())?;
            snapshot
                .assets
                .iter()
                .find(|asset| asset.id == document_id && is_ui_document_asset(asset))
        }
        _ => None,
    }
}

pub(super) fn is_ui_document_asset(asset: &AssetEntry) -> bool {
    asset.kind == "UIDocument" || ui_document_source_path(&asset.path).is_some()
}

fn ui_document_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "html" | "htm").then(|| source.to_string())
}

pub(super) fn read_ui_document_outline(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Vec<acacia_editor::ui_document::UiDocumentOutlineRow>, String> {
    let (_source_file, markup) = read_ui_document_source(snapshot, asset)?;
    let root =
        acacia_editor::ui_document::parse_ui_document(&markup).map_err(|err| err.to_string())?;
    Ok(acacia_editor::ui_document::outline_rows(&root))
}

fn read_ui_document_source(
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

fn ui_document_style_sources(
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

pub(super) fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    for candidate in [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn selected_ui_element<'a>(
    outline: &'a [acacia_editor::ui_document::UiDocumentOutlineRow],
    asset_id: &str,
    requested_asset_id: &str,
    requested_element_id: &str,
) -> Option<&'a acacia_editor::ui_document::UiDocumentOutlineRow> {
    if requested_asset_id == asset_id {
        if let Some(row) = outline.iter().find(|row| row.id == requested_element_id) {
            return Some(row);
        }
    }
    outline.first()
}

fn ui_document_style_property_rows(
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
        for property in group.properties {
            rows.push(ui_style_property_row(
                asset,
                selected,
                group.title,
                property,
                by_property.get(property.property),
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

fn ui_document_header_row(asset: &AssetEntry, collapsed: bool) -> InspectorRow {
    let mut row = blank_inspector_row("ui-section-header");
    row.group = SharedString::from("Asset Structure");
    row.value = SharedString::from(asset.name.as_str());
    row.field_key = SharedString::from(asset.id.as_str());
    row.component = SharedString::from("__ui-document");
    row.collapsed = collapsed;
    row
}

fn ui_document_element_row(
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

fn ui_document_element_detail_rows(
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

fn ui_document_stylesheet_rows(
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

fn read_linked_stylesheet(
    project_path: &str,
    ui_document_file: &Path,
    href: &str,
) -> Result<String, String> {
    let stylesheet_file = resolve_linked_stylesheet_file(project_path, ui_document_file, href)?;
    std::fs::read_to_string(&stylesheet_file)
        .map_err(|err| format!("Failed to read {}: {err}", stylesheet_file.display()))
}

fn resolve_linked_stylesheet_file(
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

fn ui_stylesheet_header_row(asset: &AssetEntry, href: &str, rule_count: usize) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("Stylesheet");
    row.name = SharedString::from(href);
    row.value = SharedString::from(format!("{rule_count} rules"));
    row.raw_value = SharedString::from(asset.id.as_str());
    row.component = SharedString::from(href);
    row
}

fn ui_stylesheet_field_row(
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

fn ui_stylesheet_note_row(asset: &AssetEntry, href: &str, name: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from(format!("Stylesheet: {href}"));
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.raw_value = SharedString::from(asset.id.as_str());
    row.component = SharedString::from(href);
    row
}

fn ui_stylesheet_error_row(asset: &AssetEntry, href: &str, message: &str) -> InspectorRow {
    let mut row = ui_stylesheet_note_row(asset, href, "Error", message);
    row.is_modified = true;
    row
}

fn ui_document_detail_row(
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
    spec: &UiStylePropertySpec,
    resolved: Option<&acacia_editor::ui_document::UiResolvedStyleProperty>,
    add_selector: Option<&str>,
) -> InspectorRow {
    let mut row = blank_inspector_row(match spec.editor {
        UiStyleEditor::Text => "ui-style-text",
        UiStyleEditor::Enum(_) => "ui-style-enum",
        UiStyleEditor::Color => "ui-style-color",
    });
    row.group = SharedString::from(group);
    row.name = SharedString::from(spec.label);
    row.value = SharedString::from(resolved.map(|style| style.value.as_str()).unwrap_or(""));
    row.editable = resolved.is_some() || add_selector.is_some();
    row.field_key = SharedString::from(spec.property);
    row.component = SharedString::from(selected.id.as_str());
    row.raw_value = SharedString::from(asset.id.as_str());
    row.value_y = SharedString::from(
        resolved
            .map(ui_style_source_label)
            .or_else(|| add_selector.map(|selector| format!("New rule {selector}")))
            .unwrap_or_else(|| "Needs id".to_string()),
    );
    match spec.editor {
        UiStyleEditor::Enum(variants) => {
            row.variants = vec_model(
                variants
                    .iter()
                    .map(|variant| SharedString::from(*variant))
                    .collect(),
            );
            row.selected_index = variants
                .iter()
                .position(|variant| *variant == row.value.as_str())
                .map(|index| index as i32)
                .unwrap_or(-1);
        }
        UiStyleEditor::Color => {
            row.swatch_color = css_swatch_color(row.value.as_str());
        }
        UiStyleEditor::Text => {}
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

pub(super) fn css_swatch_color(value: &str) -> Color {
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

pub(super) fn ui_document_error_row(message: &str) -> InspectorRow {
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

pub(super) fn ui_document_prepare_authoring_row(asset: &AssetEntry) -> InspectorRow {
    let mut row = blank_inspector_row("ui-authoring-action-row");
    row.group = SharedString::from("Asset Structure");
    row.name = SharedString::from("Authoring IDs");
    row.value = SharedString::from("Add Authoring IDs");
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}
