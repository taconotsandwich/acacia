use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::state::EditorState;

use super::paths::{
    is_css_stylesheet_path, is_ui_document_path, open_project_dir_from_state, parse_asset_id,
    resolve_asset_source_file, source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    asset_entries_from_registry, import_project_file, load_asset_registry, normalize_asset_stem,
    read_asset_registry, AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan,
    EditorProjectError, ProjectImportOptions,
};

/// Default markup for a freshly created UI document. Valid HTML-style markup that
/// `acacia_ui::parse_ui_document` parses into a panel with a label and a button.
/// Every element carries the editor's stable `data-acacia-id` so the Inspector
/// can expose an authoring hierarchy without deriving ids from order or tags.
const DEFAULT_UI_DOCUMENT: &str = "<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      #title { font-size: 18px; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" id=\"title\">New Document</label>\n      <button data-acacia-id=\"button\" id=\"button\">Click</button>\n    </panel>\n  </body>\n</html>\n";

/// Create a UI document asset at `assets/ui/<name>.html` from the default
/// template and reconcile it into the registry. Returns the project-relative
/// path. The runtime loads UI markup via the UIDocument loader; the editor only
/// needs the file plus a registry record.
pub fn create_ui_document_asset(
    state: &mut EditorState,
    name: &str,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/ui/{stem}.html");
    let document_path = project_dir.join(&relative_path);
    if document_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            document_path.display().to_string(),
        ));
    }
    if let Some(parent) = document_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&document_path, DEFAULT_UI_DOCUMENT)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(format!("Created UI document {stem}."), "assets");
    Ok(relative_path)
}

/// Edit one field of a stable UI document element and journal the file rewrite
/// for undo/redo. The element is identified only by `data-acacia-id`; missing ids
/// or duplicate ids are hard errors rather than compatibility fallbacks.
pub fn edit_ui_document_element_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let after_markup =
        crate::ui_document::edit_ui_element_field(&markup, element_id, field, value)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Edit UI document {asset_id}.{element_id}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited UI element {element_id}.{field}."), "ui");

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Edit one selector or declaration value in a stylesheet linked from a
/// UIDocument and journal the stylesheet rewrite for undo/redo. The stylesheet
/// remains a separate file; this does not inline it into the HTML.
pub fn edit_ui_document_stylesheet_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    href: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let stylesheet_file =
        resolve_ui_stylesheet_source_file(&project_dir, &source_file, asset_id, href)?;

    let before_bytes = std::fs::read(&stylesheet_file)?;
    let css = String::from_utf8(before_bytes.clone()).map_err(|_| {
        EditorProjectError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        }
    })?;
    let after_css = crate::ui_document::edit_stylesheet_field(&css, field, value)?;
    let after_bytes = after_css.into_bytes();
    let label = format!("Edit UI stylesheet {asset_id}:{href}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&stylesheet_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited UI stylesheet {href}.{field}."), "ui");

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: stylesheet_file,
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Edit one selector or declaration value in a standalone CSS asset and journal
/// the stylesheet rewrite for undo/redo.
pub fn edit_css_stylesheet_field_journaled(
    state: &mut EditorState,
    asset_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_css_stylesheet_path(&source_path) {
        return Err(EditorProjectError::NotEditableCssStylesheet(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableCssStylesheet(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let css = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableCssStylesheet(asset_id.to_string()))?;
    let after_css = crate::ui_document::edit_stylesheet_field(&css, field, value)?;
    let after_bytes = after_css.into_bytes();
    let label = format!("Edit CSS stylesheet {asset_id}.{field}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(
        format!("Edited CSS stylesheet {asset_id}.{field}."),
        "assets",
    );

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Set an Inspector-authored CSS style field for a stable UIDocument element and
/// journal every touched source file for undo/redo. The operation resolves the
/// selected element's active CSS declaration first. Existing linked declarations
/// stay in their linked `.css` file, embedded `<style>` declarations stay in the
/// HTML source, and missing declarations create an explicit `#id` rule in the
/// last editable stylesheet source.
pub fn set_ui_document_style_property_journaled(
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    property: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_markup_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_markup_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let root = crate::ui_document::parse_ui_document(&markup)?;
    let sources = ui_style_source_buffers(&project_dir, &source_file, asset_id, &markup)?;
    let source_refs = sources
        .iter()
        .map(|source| crate::ui_document::UiStylesheetSource {
            kind: source.kind,
            key: source.key.as_str(),
            css: source.css.as_str(),
        })
        .collect::<Vec<_>>();
    let resolved =
        crate::ui_document::resolve_element_style_properties(&root, element_id, &source_refs)?;
    let selector = crate::ui_document::css_selector_for_element(&root, element_id)?;
    let property = property.trim();

    let mut after_markup: Option<String> = None;
    let mut css_rewrite: Option<(PathBuf, Vec<u8>, Vec<u8>)> = None;
    let mut edited_source_label = "style".to_string();

    if let Some(active) = resolved.iter().find(|entry| entry.property == property) {
        match active.source_kind {
            crate::ui_document::UiStyleSourceKind::Inline => {
                let next = crate::ui_document::set_inline_style_property(
                    &markup, element_id, property, value,
                )?;
                after_markup = Some(next);
                edited_source_label = "inline style".to_string();
            }
            crate::ui_document::UiStyleSourceKind::EmbeddedStyle => {
                let source = sources
                    .iter()
                    .find(|source| source.key == active.source_key)
                    .ok_or_else(|| {
                        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(
                            active.source_key.clone(),
                        )
                    })?;
                let field = stylesheet_declaration_field(active)?;
                let after_css =
                    crate::ui_document::edit_stylesheet_field(&source.css, &field, value)?;
                after_markup = Some(replace_embedded_style_block(&markup, source, &after_css)?);
                edited_source_label = active.source_key.clone();
            }
            crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
                let source = sources
                    .iter()
                    .find(|source| source.key == active.source_key)
                    .ok_or_else(|| {
                        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(
                            active.source_key.clone(),
                        )
                    })?;
                let field = stylesheet_declaration_field(active)?;
                let after_css =
                    crate::ui_document::edit_stylesheet_field(&source.css, &field, value)?;
                let linked_file = source.linked_file.clone().ok_or_else(|| {
                    EditorProjectError::InvalidUiStylesheetHref {
                        asset: asset_id.to_string(),
                        href: active.source_key.clone(),
                    }
                })?;
                css_rewrite = Some((
                    linked_file,
                    source.css.as_bytes().to_vec(),
                    after_css.into_bytes(),
                ));
                edited_source_label = active.source_key.clone();
            }
        }
    } else if let Some(source) = sources.iter().rev().find(|source| {
        matches!(
            source.kind,
            crate::ui_document::UiStyleSourceKind::EmbeddedStyle
                | crate::ui_document::UiStyleSourceKind::LinkedStylesheet
        )
    }) {
        let after_css =
            crate::ui_document::set_stylesheet_property(&source.css, &selector, property, value)?;
        match source.kind {
            crate::ui_document::UiStyleSourceKind::EmbeddedStyle => {
                after_markup = Some(replace_embedded_style_block(&markup, source, &after_css)?);
                edited_source_label = source.key.clone();
            }
            crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
                let linked_file = source.linked_file.clone().ok_or_else(|| {
                    EditorProjectError::InvalidUiStylesheetHref {
                        asset: asset_id.to_string(),
                        href: source.key.clone(),
                    }
                })?;
                css_rewrite = Some((
                    linked_file,
                    source.css.as_bytes().to_vec(),
                    after_css.into_bytes(),
                ));
                edited_source_label = source.key.clone();
            }
            crate::ui_document::UiStyleSourceKind::Inline => {}
        }
    } else {
        let rule = format!("{selector} {{\n  {property}: {};\n}}\n", value.trim());
        after_markup = Some(insert_embedded_style_block(&markup, &rule)?);
        edited_source_label = "style:0".to_string();
    }

    let registry_toml = registry.to_toml()?;
    let label = format!("Set UI style {asset_id}.{element_id}.{property}");
    let mut rewrites = Vec::new();

    if let Some(next_markup) = after_markup {
        let after_bytes = next_markup.into_bytes();
        if after_bytes != before_markup_bytes {
            write_project_file_atomically(&source_file, &after_bytes)?;
            rewrites.push(AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file.clone(),
                asset_id: id,
                created: false,
                before_bytes: before_markup_bytes,
                after_bytes,
            });
        }
    }

    if let Some((file, before_bytes, after_bytes)) = css_rewrite {
        if after_bytes != before_bytes {
            write_project_file_atomically(&file, &after_bytes)?;
            rewrites.push(AssetFileRewrite {
                file,
                reimport_file: source_file.clone(),
                asset_id: id,
                created: false,
                before_bytes,
                after_bytes,
            });
        }
    }

    if !rewrites.is_empty() {
        let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
        state.replace_assets_undoable(
            label.clone(),
            asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
        );
        state.report_info(
            format!("Set UI style {element_id}.{property} in {edited_source_label}."),
            "ui",
        );
    }

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites,
    })
}

/// Insert one authored UI element template into a UIDocument source file and
/// journal the rewrite for undo/redo. `parent_element_id == ""` inserts under
/// the document body; otherwise the parent is resolved by required
/// `data-acacia-id`.
pub fn insert_ui_document_element_template_journaled(
    state: &mut EditorState,
    asset_id: &str,
    parent_element_id: &str,
    template_key: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let (after_markup, inserted_id) =
        crate::ui_document::insert_ui_element_template(&markup, parent_element_id, template_key)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Insert UI document {asset_id}.{inserted_id}");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok((
            AssetFilesystemOperation {
                label,
                project_dir,
                before_registry_toml: registry_toml.clone(),
                after_registry_toml: registry_toml,
                moves: Vec::new(),
                rewrites: Vec::new(),
            },
            inserted_id,
        ));
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Inserted UI element {inserted_id}."), "ui");

    Ok((
        AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: vec![AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file,
                asset_id: id,
                created: false,
                before_bytes,
                after_bytes,
            }],
        },
        inserted_id,
    ))
}

/// Add explicit `data-acacia-id` attributes to authored elements in a UIDocument
/// source file and journal the rewrite for undo/redo. This is an intentional
/// source migration step for imported HTML; the parser and editor paths remain
/// strict after the ids have been written.
pub fn prepare_ui_document_authoring_ids_journaled(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(AssetFilesystemOperation, usize), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let (after_markup, inserted_count) = crate::ui_document::add_missing_authoring_ids(&markup)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Prepare UI document {asset_id} authoring ids");
    let registry_toml = registry.to_toml()?;

    if after_bytes == before_bytes {
        return Ok((
            AssetFilesystemOperation {
                label,
                project_dir,
                before_registry_toml: registry_toml.clone(),
                after_registry_toml: registry_toml,
                moves: Vec::new(),
                rewrites: Vec::new(),
            },
            inserted_count,
        ));
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));

    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Added {inserted_count} UI authoring ids."), "ui");

    Ok((
        AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: vec![AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file,
                asset_id: id,
                created: false,
                before_bytes,
                after_bytes,
            }],
        },
        inserted_count,
    ))
}

pub(super) struct UiStyleSourceBuffer {
    pub(super) kind: crate::ui_document::UiStyleSourceKind,
    pub(super) key: String,
    pub(super) css: String,
    pub(super) linked_file: Option<PathBuf>,
    pub(super) embedded_range: Option<Range<usize>>,
}

pub(super) fn resolve_ui_stylesheet_source_file(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    href: &str,
) -> Result<PathBuf, EditorProjectError> {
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
        return Err(EditorProjectError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        });
    }

    let document_dir = ui_document_file.parent().unwrap_or(project_dir);
    let candidate = document_dir.join(href_path);
    if !candidate.is_file() {
        return Err(EditorProjectError::UiStylesheetNotFound {
            asset: asset_id.to_string(),
            href: href.to_string(),
        });
    }

    let project_root = project_dir.canonicalize()?;
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        });
    }
    Ok(candidate)
}

pub(super) fn ui_style_source_buffers(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    markup: &str,
) -> Result<Vec<UiStyleSourceBuffer>, EditorProjectError> {
    let mut sources = Vec::new();
    for block in crate::ui_document::embedded_style_blocks(markup) {
        sources.push(UiStyleSourceBuffer {
            kind: crate::ui_document::UiStyleSourceKind::EmbeddedStyle,
            key: format!("style:{}", block.index),
            css: block.css,
            linked_file: None,
            embedded_range: Some(block.content_range),
        });
    }
    for href in crate::ui_document::linked_stylesheet_hrefs(markup)? {
        let stylesheet_file =
            resolve_ui_stylesheet_source_file(project_dir, ui_document_file, asset_id, &href)?;
        let css = std::fs::read_to_string(&stylesheet_file).map_err(|_| {
            EditorProjectError::InvalidUiStylesheetHref {
                asset: asset_id.to_string(),
                href: href.clone(),
            }
        })?;
        sources.push(UiStyleSourceBuffer {
            kind: crate::ui_document::UiStyleSourceKind::LinkedStylesheet,
            key: href,
            css,
            linked_file: Some(stylesheet_file),
            embedded_range: None,
        });
    }
    Ok(sources)
}

pub(super) fn stylesheet_declaration_field(
    property: &crate::ui_document::UiResolvedStyleProperty,
) -> Result<String, EditorProjectError> {
    let rule = property.rule_index.ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(property.property.clone())
    })?;
    let declaration = property.declaration_index.ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(property.property.clone())
    })?;
    Ok(format!("decl:{rule}:{declaration}"))
}

pub(super) fn replace_embedded_style_block(
    markup: &str,
    source: &UiStyleSourceBuffer,
    css: &str,
) -> Result<String, EditorProjectError> {
    let range = source.embedded_range.clone().ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(source.key.clone())
    })?;
    let mut next = String::with_capacity(markup.len() - (range.end - range.start) + css.len());
    next.push_str(&markup[..range.start]);
    next.push_str(css);
    next.push_str(&markup[range.end..]);
    Ok(next)
}

pub(super) fn insert_embedded_style_block(
    markup: &str,
    css: &str,
) -> Result<String, EditorProjectError> {
    let lower = markup.to_ascii_lowercase();
    let Some(head_close) = lower.find("</head>") else {
        return Err(crate::ui_document::UiDocumentError::MissingRoot.into());
    };
    let mut next = String::with_capacity(markup.len() + css.len() + 20);
    next.push_str(&markup[..head_close]);
    if !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str("<style>\n");
    next.push_str(css);
    if !css.ends_with('\n') {
        next.push('\n');
    }
    next.push_str("</style>\n");
    next.push_str(&markup[head_close..]);
    Ok(next)
}
