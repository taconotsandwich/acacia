use crate::state::{AssetEntry, Node};
use std::path::{Path, PathBuf};

pub fn ui_document_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "html" | "htm").then(|| source.to_string())
}

pub fn read_ui_document_source(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), String> {
    let source = ui_document_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a UIDocument source.", asset.id))?;
    let source_file = project_source_file(project_path, &source)
        .ok_or_else(|| format!("UI document source '{source}' was not found."))?;
    let markup = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    Ok((source_file, markup))
}

pub fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

pub fn read_ui_document_outline(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<Vec<crate::ui_document::UiDocumentOutlineRow>, String> {
    let (_source_file, markup) = read_ui_document_source(project_path, asset)?;
    let source = crate::ui_document::ui_source(&markup);
    Ok(crate::ui_document::outline_rows(&source))
}

pub fn is_ui_document_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.compileduidocument"
        || ui_document_source_path(&asset.path).is_some()
}

pub fn is_node_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.node.nodeasset" || node_asset_source_path(&asset.path).is_some()
}

pub fn node_asset_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "acacia").then(|| source.to_string())
}

pub fn read_node_asset_nodes(project_path: &str, asset: &AssetEntry) -> Result<Vec<Node>, String> {
    let (_, node_file) = read_node_asset(project_path, asset)?;
    let format_version = node_file.header.format_version;
    Ok(node_file
        .nodes
        .into_iter()
        .map(|node| Node::from_node_data(node, format_version))
        .collect())
}

pub fn is_css_stylesheet_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.cascadingstylesheets"
        || css_stylesheet_source_path(&asset.path).is_some()
}

pub fn css_stylesheet_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "css").then(|| source.to_string())
}

pub fn read_css_asset_source(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), String> {
    let source = css_stylesheet_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a CSS stylesheet source.", asset.id))?;
    let source_file = project_source_file(project_path, &source)
        .ok_or_else(|| format!("CSS stylesheet source '{source}' was not found."))?;
    let css = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    Ok((source_file, css))
}

pub fn read_linked_stylesheet(
    project_path: &str,
    ui_document_file: &Path,
    href: &str,
) -> Result<String, String> {
    let stylesheet_file =
        resolve_linked_stylesheet_file(Path::new(project_path), ui_document_file, href)
            .map_err(|error| error.to_string())?;
    std::fs::read_to_string(&stylesheet_file)
        .map_err(|err| format!("Failed to read {}: {err}", stylesheet_file.display()))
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
    let canonical =
        candidate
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

pub fn read_node_asset(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<(PathBuf, acacia_node::NodeFile), String> {
    let source = node_asset_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a Node asset source.", asset.id))?;
    let source_file = project_source_file(project_path, &source)
        .ok_or_else(|| format!("Node asset source '{source}' was not found."))?;
    let content = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    let node_file = acacia_node::parse_node_file(&content)
        .map_err(|err| format!("Failed to parse {}: {err}", source_file.display()))?;
    Ok((source_file, node_file))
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
    ResolveStylesheet {
        href: String,
        source: std::io::Error,
    },
}

#[cfg(test)]
#[path = "tests/authoring_source.rs"]
mod tests;

/// Whether `path` names a decodable image (matches the workspace `image`
/// features). The subasset fragment, if any, is ignored.
pub fn is_image_path(path: &str) -> bool {
    let path = path.split('#').next().unwrap_or(path);
    matches!(
        path.rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr")
    )
}
