use std::ops::Range;
use std::path::{Path, PathBuf};

use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;

use crate::state::EditorState;

use super::super::paths::{
    is_ui_document_path, open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
use super::super::{
    asset_entries_from_store, begin_journaled_asset_write, committed_generation,
    import_project_file, AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan,
    EditorProjectError, ProjectImportOptions,
};

/// Edit one selector or declaration value in a stylesheet linked from a
/// UIDocument and journal the stylesheet rewrite for undo/redo. The stylesheet
/// remains a separate file; this does not inline it into the HTML.
pub fn edit_ui_document_stylesheet_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    href: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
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

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&stylesheet_file, &after_bytes)?;
    drop(write);
    let _ = import_project_file(service, &source_file, ProjectImportOptions::new(true));
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;

    let transaction_id = state.record_asset_filesystem_edit(
        label.clone(),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited UI stylesheet {href}.{field}."), "ui");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: stylesheet_file,
            reimport_file: source_file,
            asset_id: id,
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
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    property: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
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
                before_bytes,
                after_bytes,
            });
        }
    }

    let (transaction_id, after_generation_sha256) = if rewrites.is_empty() {
        (
            crate::EditorTransactionId::new(),
            before_generation_sha256.clone(),
        )
    } else {
        drop(write);
        let _ = import_project_file(service, &source_file, ProjectImportOptions::new(true));
        let store = ProjectImportStore::open(&project_dir)?;
        let transaction_id = state.record_asset_filesystem_edit(
            label.clone(),
            asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
        );
        state.report_info(
            format!("Set UI style {element_id}.{property} in {edited_source_label}."),
            "ui",
        );
        (transaction_id, committed_generation(&store)?)
    };

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites,
    })
}

struct UiStyleSourceBuffer {
    kind: crate::ui_document::UiStyleSourceKind,
    key: String,
    css: String,
    linked_file: Option<PathBuf>,
    embedded_range: Option<Range<usize>>,
}

fn resolve_ui_stylesheet_source_file(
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
        || !extension.eq_ignore_ascii_case("css")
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

fn ui_style_source_buffers(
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

fn stylesheet_declaration_field(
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

fn replace_embedded_style_block(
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

fn insert_embedded_style_block(markup: &str, css: &str) -> Result<String, EditorProjectError> {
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
