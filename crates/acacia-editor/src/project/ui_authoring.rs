use std::ops::Range;
use std::path::{Path, PathBuf};

use super::EditorProjectError;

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
