use crate::project::UiAuthoringError;
use acacia_editor::project::AssetFilesystemOperation;
use acacia_editor::project::asset_document::sources::{AssetSourceDescription, AssetSourceRewrite};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;
use std::ops::Range;
use std::path::{Path, PathBuf};

pub fn edit_ui_document_stylesheet_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    href: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let (operation, ()) = crate::project::open_source(state, asset_id, UiAuthoringError::NotEditableUiDocument)?
        .rewrite_sources::<_, UiAuthoringError>(
        service,
        state,
        "ui",
        |_: &()| AssetSourceDescription {
            label: format!("Edit UI stylesheet {asset_id}:{href}.{field}"),
            report: format!("Edited UI stylesheet {href}.{field}."),
        },
        |project_dir, source_file| {
            require_document(source_file, asset_id)?;
            let file = resolve_ui_stylesheet_source_file(project_dir, source_file, asset_id, href)?;
            let before_bytes = std::fs::read(&file)?;
            let css = std::str::from_utf8(&before_bytes).map_err(|_| UiAuthoringError::InvalidUiStylesheetHref {
                asset: asset_id.into(),
                href: href.into(),
            })?;
            let after_bytes = crate::ui_document::edit_stylesheet_field(css, field, value)?.into_bytes();
            Ok((
                vec![AssetSourceRewrite {
                    file,
                    before_bytes,
                    after_bytes,
                }],
                (),
            ))
        },
    )?;
    Ok(operation)
}

pub fn set_ui_document_style_property_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    property: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let label = format!("Set UI style {asset_id}.{element_id}.{}", property.trim());
    let report = format!("Set UI style {element_id}.{}.", property.trim());
    set_ui_document_style_properties_inner(
        service,
        state,
        asset_id,
        element_id,
        &[(property, value)],
        &label,
        &report,
        false,
    )
}

pub fn set_ui_document_style_properties_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    properties: &[(&str, &str)],
    action_label: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let label = format!("{action_label} ({asset_id}.{element_id})");
    let report = format!("{action_label} on UI element {element_id}.");
    set_ui_document_style_properties_inner(service, state, asset_id, element_id, properties, &label, &report, true)
}

#[allow(clippy::too_many_arguments)]
fn set_ui_document_style_properties_inner(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    properties: &[(&str, &str)],
    action_label: &str,
    action_report: &str,
    allow_inline_fallback: bool,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    if properties.is_empty() {
        return Err(crate::ui_document::UiDocumentError::EmptyStylesheetDeclarationValue.into());
    }
    let (operation, _) = crate::project::open_source(state, asset_id, UiAuthoringError::NotEditableUiDocument)?
        .rewrite_sources::<_, UiAuthoringError>(
        service,
        state,
        "ui",
        |source_label: &String| AssetSourceDescription {
            label: action_label.to_string(),
            report: if properties.len() == 1 {
                format!(
                    "Set UI style {element_id}.{} in {source_label}.",
                    properties[0].0.trim()
                )
            } else {
                action_report.to_string()
            },
        },
        |project_dir, source_file| {
            apply_style_property_batch(
                project_dir,
                source_file,
                asset_id,
                element_id,
                properties,
                allow_inline_fallback,
            )
        },
    )?;
    Ok(operation)
}

struct LinkedStylesheetBuffer {
    href: String,
    file: PathBuf,
    before_bytes: Vec<u8>,
    css: String,
}

fn apply_style_property_batch(
    project_dir: &Path,
    source_file: &Path,
    asset_id: &str,
    element_id: &str,
    properties: &[(&str, &str)],
    allow_inline_fallback: bool,
) -> Result<(Vec<AssetSourceRewrite>, String), UiAuthoringError> {
    require_document(source_file, asset_id)?;
    let before_markup_bytes = std::fs::read(source_file)?;
    let mut markup = String::from_utf8(before_markup_bytes.clone())
        .map_err(|_| UiAuthoringError::NotEditableUiDocument(asset_id.to_string()))?;
    let initial_source = crate::ui_document::ui_source(&markup);
    let mut linked = load_linked_stylesheet_buffers(project_dir, source_file, asset_id, &initial_source)?;
    let mut edited_source_label = "style".to_string();

    for &(raw_property, value) in properties {
        let property = raw_property.trim();
        let source = crate::ui_document::ui_source(&markup);
        let embedded = crate::ui_document::embedded_style_blocks(&markup);
        let embedded_keys = embedded
            .iter()
            .map(|block| format!("style:{}", block.index))
            .collect::<Vec<_>>();
        let embedded_refs = embedded
            .iter()
            .zip(&embedded_keys)
            .map(|(block, key)| crate::ui_document::UiStylesheetSource {
                kind: crate::ui_document::UiStyleSourceKind::EmbeddedStyle,
                key: key.as_str(),
                css: block.css.as_str(),
            })
            .collect();
        let linked_refs = linked
            .iter()
            .map(|buffer| crate::ui_document::UiStylesheetSource {
                kind: crate::ui_document::UiStyleSourceKind::LinkedStylesheet,
                key: buffer.href.as_str(),
                css: buffer.css.as_str(),
            })
            .collect();
        let source_refs = crate::ui_document::in_cascade_order(&source, embedded_refs, linked_refs);

        let resolved = crate::ui_document::resolve_element_style_properties(&source, element_id, &source_refs)?;
        if let Some(active) = resolved.iter().find(|entry| entry.property == property) {
            match active.source_kind {
                crate::ui_document::UiStyleSourceKind::Inline => {
                    markup = crate::ui_document::set_inline_style_property(
                        Some(source_file),
                        &markup,
                        element_id,
                        property,
                        value,
                    )?;
                    edited_source_label = "inline style".to_string();
                }
                crate::ui_document::UiStyleSourceKind::EmbeddedStyle => {
                    let block_idx = embedded_keys
                        .iter()
                        .position(|key| key == &active.source_key)
                        .ok_or_else(|| {
                            crate::ui_document::UiDocumentError::UnsupportedStylesheetField(active.source_key.clone())
                        })?;
                    let block = &embedded[block_idx];
                    let field = stylesheet_declaration_field(active)?;
                    let after_css = crate::ui_document::edit_stylesheet_field(&block.css, &field, value)?;
                    markup = replace_range_in_markup(&markup, block.content_range.clone(), &after_css);
                    edited_source_label = active.source_key.clone();
                }
                crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
                    let buffer = linked
                        .iter_mut()
                        .find(|buffer| buffer.href == active.source_key)
                        .ok_or_else(|| {
                            crate::ui_document::UiDocumentError::UnsupportedStylesheetField(active.source_key.clone())
                        })?;
                    let field = stylesheet_declaration_field(active)?;
                    buffer.css = crate::ui_document::edit_stylesheet_field(&buffer.css, &field, value)?;
                    edited_source_label = active.source_key.clone();
                }
            }
            continue;
        }

        let selector = match crate::ui_document::css_selector_for_element(&source, element_id) {
            Ok(selector) => selector,
            Err(crate::ui_document::UiDocumentError::MissingCssTargetId { .. }) if allow_inline_fallback => {
                markup = crate::ui_document::set_inline_style_property(
                    Some(source_file),
                    &markup,
                    element_id,
                    property,
                    value,
                )?;
                edited_source_label = "inline style".to_string();
                continue;
            }
            Err(err) => return Err(err.into()),
        };

        if let Some(buffer) = linked.last_mut() {
            buffer.css = crate::ui_document::set_stylesheet_property(&buffer.css, &selector, property, value)?;
            edited_source_label = buffer.href.clone();
        } else if let Some((block, key)) = embedded.last().zip(embedded_keys.last()) {
            let after_css = crate::ui_document::set_stylesheet_property(&block.css, &selector, property, value)?;
            markup = replace_range_in_markup(&markup, block.content_range.clone(), &after_css);
            edited_source_label = key.clone();
        } else {
            let rule = format!("{selector} {{\n  {property}: {};\n}}\n", value.trim());
            markup = crate::ui_document::insert_embedded_style_block(&markup, &rule)?;
            edited_source_label = "style:0".to_string();
        }
    }

    let mut rewrites = Vec::new();
    let after_markup_bytes = markup.into_bytes();
    if after_markup_bytes != before_markup_bytes {
        rewrites.push(AssetSourceRewrite {
            file: source_file.to_path_buf(),
            before_bytes: before_markup_bytes,
            after_bytes: after_markup_bytes,
        });
    }
    for buffer in linked {
        let after_bytes = buffer.css.into_bytes();
        if after_bytes != buffer.before_bytes {
            rewrites.push(AssetSourceRewrite {
                file: buffer.file,
                before_bytes: buffer.before_bytes,
                after_bytes,
            });
        }
    }
    Ok((rewrites, edited_source_label))
}

fn load_linked_stylesheet_buffers(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    source: &acacia_ui_compiler::UISourceDocument,
) -> Result<Vec<LinkedStylesheetBuffer>, UiAuthoringError> {
    let mut buffers = Vec::new();
    for href in source.stylesheet_links() {
        let stylesheet_file = resolve_ui_stylesheet_source_file(project_dir, ui_document_file, asset_id, href)?;
        let before_bytes = std::fs::read(&stylesheet_file).map_err(|_| UiAuthoringError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        })?;
        let css = String::from_utf8(before_bytes.clone()).map_err(|_| UiAuthoringError::InvalidUiStylesheetHref {
            asset: asset_id.to_string(),
            href: href.to_string(),
        })?;
        buffers.push(LinkedStylesheetBuffer {
            href: href.to_string(),
            file: stylesheet_file,
            before_bytes,
            css,
        });
    }
    Ok(buffers)
}

fn replace_range_in_markup(markup: &str, range: Range<usize>, css: &str) -> String {
    let mut next = String::with_capacity(markup.len() - (range.end - range.start) + css.len());
    next.push_str(&markup[..range.start]);
    next.push_str(css);
    next.push_str(&markup[range.end..]);
    next
}

fn require_document(file: &Path, asset_id: &str) -> Result<(), UiAuthoringError> {
    if file.extension().and_then(|extension| extension.to_str()) != Some("html") {
        return Err(UiAuthoringError::NotEditableUiDocument(asset_id.into()));
    }
    Ok(())
}

fn resolve_ui_stylesheet_source_file(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    href: &str,
) -> Result<PathBuf, UiAuthoringError> {
    use crate::authoring_source::{LinkedStylesheetError, resolve_linked_stylesheet_file};
    resolve_linked_stylesheet_file(project_dir, ui_document_file, href).map_err(|error| match error {
        LinkedStylesheetError::InvalidHref | LinkedStylesheetError::OutsideProject => {
            UiAuthoringError::InvalidUiStylesheetHref {
                asset: asset_id.into(),
                href: href.trim().into(),
            }
        }
        LinkedStylesheetError::Missing { href } => UiAuthoringError::UiStylesheetNotFound {
            asset: asset_id.into(),
            href,
        },
        LinkedStylesheetError::ResolveProject(source) | LinkedStylesheetError::ResolveStylesheet { source, .. } => {
            source.into()
        }
    })
}

fn stylesheet_declaration_field(
    property: &crate::ui_document::UiResolvedStyleProperty,
) -> Result<String, UiAuthoringError> {
    let rule = property
        .rule_index
        .ok_or_else(|| crate::ui_document::UiDocumentError::UnsupportedStylesheetField(property.property.clone()))?;
    let declaration = property
        .declaration_index
        .ok_or_else(|| crate::ui_document::UiDocumentError::UnsupportedStylesheetField(property.property.clone()))?;
    Ok(format!("decl:{rule}:{declaration}"))
}
