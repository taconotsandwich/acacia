use acacia_editor::authoring_source::project_source_file;
use acacia_editor::state::AssetEntry;
use std::path::{Path, PathBuf};
pub fn ui_document_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source).extension().and_then(|value| value.to_str())?;
    matches!(ext, "html" | "htm").then(|| source.to_string())
}

pub fn read_ui_document_source(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), AuthoringSourceError> {
    let source = ui_document_source_path(&asset.path).ok_or_else(|| AuthoringSourceError::NotUiDocument {
        asset_id: asset.id.clone(),
    })?;
    let source_file = project_source_file(project_path, &source)
        .ok_or(AuthoringSourceError::UiDocumentNotFound { path: source })?;
    let markup = std::fs::read_to_string(&source_file).map_err(|source| AuthoringSourceError::ReadFile {
        path: source_file.clone(),
        source,
    })?;
    Ok((source_file, markup))
}

pub fn read_ui_document_outline(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<Vec<crate::ui_document::UiDocumentOutlineRow>, AuthoringSourceError> {
    let (_source_file, markup) = read_ui_document_source(project_path, asset)?;
    let source = crate::ui_document::ui_source(&markup);
    Ok(crate::ui_document::outline_rows(&source))
}

pub fn is_ui_document_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.compileduidocument" || ui_document_source_path(&asset.path).is_some()
}

pub fn is_css_stylesheet_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.cascadingstylesheets" || css_stylesheet_source_path(&asset.path).is_some()
}

pub fn css_stylesheet_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source).extension().and_then(|value| value.to_str())?;
    matches!(ext, "css").then(|| source.to_string())
}

pub fn read_css_asset_source(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), AuthoringSourceError> {
    let source = css_stylesheet_source_path(&asset.path).ok_or_else(|| AuthoringSourceError::NotCssStylesheet {
        asset_id: asset.id.clone(),
    })?;
    let source_file = project_source_file(project_path, &source)
        .ok_or(AuthoringSourceError::CssStylesheetNotFound { path: source })?;
    let css = std::fs::read_to_string(&source_file).map_err(|source| AuthoringSourceError::ReadFile {
        path: source_file.clone(),
        source,
    })?;
    Ok((source_file, css))
}

pub fn read_linked_stylesheet(
    project_path: &str,
    ui_document_file: &Path,
    href: &str,
) -> Result<String, AuthoringSourceError> {
    let stylesheet_file = resolve_linked_stylesheet_file(Path::new(project_path), ui_document_file, href)?;
    std::fs::read_to_string(&stylesheet_file).map_err(|source| AuthoringSourceError::ReadFile {
        path: stylesheet_file,
        source,
    })
}

pub fn resolve_linked_stylesheet_file(
    project_dir: &Path,
    ui_document_file: &Path,
    href: &str,
) -> Result<PathBuf, LinkedStylesheetError> {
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
        return Err(LinkedStylesheetError::InvalidHref);
    }

    let document_dir = ui_document_file.parent().unwrap_or(project_dir);
    let candidate = document_dir.join(href_path);
    if !candidate.is_file() {
        return Err(LinkedStylesheetError::Missing { href: href.into() });
    }
    let project_root = project_dir
        .canonicalize()
        .map_err(LinkedStylesheetError::ResolveProject)?;
    let canonical = candidate
        .canonicalize()
        .map_err(|source| LinkedStylesheetError::ResolveStylesheet {
            href: href.into(),
            source,
        })?;
    if !canonical.starts_with(project_root) {
        return Err(LinkedStylesheetError::OutsideProject);
    }
    Ok(candidate)
}

#[derive(Debug, thiserror::Error)]
pub enum AuthoringSourceError {
    #[error("Asset {asset_id} is not a UIDocument source.")]
    NotUiDocument { asset_id: String },
    #[error("UI document source '{path}' was not found.")]
    UiDocumentNotFound { path: String },
    #[error("Asset {asset_id} is not a CSS stylesheet source.")]
    NotCssStylesheet { asset_id: String },
    #[error("CSS stylesheet source '{path}' was not found.")]
    CssStylesheetNotFound { path: String },
    #[error(transparent)]
    LinkedStylesheet(#[from] LinkedStylesheetError),
    #[error("Failed to read {}: {source}", .path.display())]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum LinkedStylesheetError {
    #[error("Only project-local relative .css stylesheet hrefs are editable.")]
    InvalidHref,
    #[error("Stylesheet file '{href}' was not found.")]
    Missing { href: String },
    #[error("Stylesheet href must stay inside the project.")]
    OutsideProject,
    #[error("Failed to resolve project path: {0}")]
    ResolveProject(#[source] std::io::Error),
    #[error("Failed to resolve stylesheet '{href}': {source}")]
    ResolveStylesheet { href: String, source: std::io::Error },
}

#[cfg(test)]
#[path = "tests/authoring_source.rs"]
mod tests;
