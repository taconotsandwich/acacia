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
    let (operation, ()) =
        crate::project::open_source(state, asset_id, UiAuthoringError::NotEditableUiDocument)?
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
                let file =
                    resolve_ui_stylesheet_source_file(project_dir, source_file, asset_id, href)?;
                let before_bytes = std::fs::read(&file)?;
                let css = std::str::from_utf8(&before_bytes).map_err(|_| {
                    UiAuthoringError::InvalidUiStylesheetHref {
                        asset: asset_id.into(),
                        href: href.into(),
                    }
                })?;
                let after_bytes =
                    crate::ui_document::edit_stylesheet_field(css, field, value)?.into_bytes();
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
    let (operation, _) =
        crate::project::open_source(state, asset_id, UiAuthoringError::NotEditableUiDocument)?
            .rewrite_sources::<_, UiAuthoringError>(
            service,
            state,
            "ui",
            |label: &String| AssetSourceDescription {
                label: format!("Set UI style {asset_id}.{element_id}.{}", property.trim()),
                report: format!("Set UI style {element_id}.{} in {label}.", property.trim()),
            },
            |project_dir, source_file| {
                require_document(source_file, asset_id)?;
                let before_markup_bytes = std::fs::read(source_file)?;
                let markup = String::from_utf8(before_markup_bytes.clone())
                    .map_err(|_| UiAuthoringError::NotEditableUiDocument(asset_id.to_string()))?;
                let source = crate::ui_document::ui_source(&markup);
                let sources =
                    ui_style_source_buffers(project_dir, source_file, asset_id, &markup, &source)?;
                let source_refs = sources
                    .iter()
                    .map(|source| crate::ui_document::UiStylesheetSource {
                        kind: source.kind,
                        key: source.key.as_str(),
                        css: source.css.as_str(),
                    })
                    .collect::<Vec<_>>();
                let resolved = crate::ui_document::resolve_element_style_properties(
                    &source,
                    element_id,
                    &source_refs,
                )?;
                let selector = crate::ui_document::css_selector_for_element(&source, element_id)?;
                let property = property.trim();

                let mut after_markup: Option<String> = None;
                let mut css_rewrite: Option<(PathBuf, Vec<u8>, Vec<u8>)> = None;
                let mut edited_source_label = "style".to_string();

                if let Some(active) = resolved.iter().find(|entry| entry.property == property) {
                    match active.source_kind {
                        crate::ui_document::UiStyleSourceKind::Inline => {
                            let next = crate::ui_document::set_inline_style_property(
                                Some(source_file),
                                &markup,
                                element_id,
                                property,
                                value,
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
                            let after_css = crate::ui_document::edit_stylesheet_field(
                                &source.css,
                                &field,
                                value,
                            )?;
                            after_markup =
                                Some(replace_embedded_style_block(&markup, source, &after_css)?);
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
                            let after_css = crate::ui_document::edit_stylesheet_field(
                                &source.css,
                                &field,
                                value,
                            )?;
                            let linked_file = source.linked_file.clone().ok_or_else(|| {
                                UiAuthoringError::InvalidUiStylesheetHref {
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
                    let after_css = crate::ui_document::set_stylesheet_property(
                        &source.css,
                        &selector,
                        property,
                        value,
                    )?;
                    match source.kind {
                        crate::ui_document::UiStyleSourceKind::EmbeddedStyle => {
                            after_markup =
                                Some(replace_embedded_style_block(&markup, source, &after_css)?);
                            edited_source_label = source.key.clone();
                        }
                        crate::ui_document::UiStyleSourceKind::LinkedStylesheet => {
                            let linked_file = source.linked_file.clone().ok_or_else(|| {
                                UiAuthoringError::InvalidUiStylesheetHref {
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
                    after_markup = Some(crate::ui_document::insert_embedded_style_block(
                        &markup, &rule,
                    )?);
                    edited_source_label = "style:0".to_string();
                }

                let mut rewrites = Vec::new();
                if let Some(markup) = after_markup {
                    rewrites.push(AssetSourceRewrite {
                        file: source_file.to_path_buf(),
                        before_bytes: before_markup_bytes,
                        after_bytes: markup.into_bytes(),
                    });
                }
                if let Some((file, before_bytes, after_bytes)) = css_rewrite {
                    rewrites.push(AssetSourceRewrite {
                        file,
                        before_bytes,
                        after_bytes,
                    });
                }
                Ok((rewrites, edited_source_label))
            },
        )?;
    Ok(operation)
}

fn require_document(file: &Path, asset_id: &str) -> Result<(), UiAuthoringError> {
    if file.extension().and_then(|extension| extension.to_str()) != Some("html") {
        return Err(UiAuthoringError::NotEditableUiDocument(asset_id.into()));
    }
    Ok(())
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
) -> Result<PathBuf, UiAuthoringError> {
    use crate::authoring_source::{LinkedStylesheetError, resolve_linked_stylesheet_file};
    resolve_linked_stylesheet_file(project_dir, ui_document_file, href).map_err(|error| match error
    {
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
        LinkedStylesheetError::ResolveProject(source)
        | LinkedStylesheetError::ResolveStylesheet { source, .. } => source.into(),
    })
}

fn ui_style_source_buffers(
    project_dir: &Path,
    ui_document_file: &Path,
    asset_id: &str,
    markup: &str,
    source: &acacia_ui_compiler::UiSourceDocument,
) -> Result<Vec<UiStyleSourceBuffer>, UiAuthoringError> {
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
    for href in source.stylesheet_links() {
        let stylesheet_file =
            resolve_ui_stylesheet_source_file(project_dir, ui_document_file, asset_id, href)?;
        let css = std::fs::read_to_string(&stylesheet_file).map_err(|_| {
            UiAuthoringError::InvalidUiStylesheetHref {
                asset: asset_id.to_string(),
                href: href.to_string(),
            }
        })?;
        sources.push(UiStyleSourceBuffer {
            kind: crate::ui_document::UiStyleSourceKind::LinkedStylesheet,
            key: href.to_string(),
            css,
            linked_file: Some(stylesheet_file),
            embedded_range: None,
        });
    }
    Ok(sources)
}

fn stylesheet_declaration_field(
    property: &crate::ui_document::UiResolvedStyleProperty,
) -> Result<String, UiAuthoringError> {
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
) -> Result<String, UiAuthoringError> {
    let range = source.embedded_range.clone().ok_or_else(|| {
        crate::ui_document::UiDocumentError::UnsupportedStylesheetField(source.key.clone())
    })?;
    let mut next = String::with_capacity(markup.len() - (range.end - range.start) + css.len());
    next.push_str(&markup[..range.start]);
    next.push_str(css);
    next.push_str(&markup[range.end..]);
    Ok(next)
}
