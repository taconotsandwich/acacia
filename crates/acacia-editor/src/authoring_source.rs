use crate::state::{AssetEntry, Node};
use std::path::{Path, PathBuf};

pub fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    [project_dir.join(source), project_dir.join("assets").join(source)]
        .into_iter()
        .find(|candidate| candidate.is_file())
}

pub fn is_node_asset(asset: &AssetEntry) -> bool {
    (asset.kind == "acacia.node.nodeasset" && !is_ui_document_path(&asset.path))
        || node_asset_source_path(&asset.path).is_some()
}

pub fn is_ui_document_path(path: &str) -> bool {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    Path::new(source)
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

pub fn node_asset_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source).extension().and_then(|value| value.to_str())?;
    matches!(ext, "acacia").then(|| source.to_string())
}

/// Failure reading or parsing a project's authored `.acacia` node asset.
#[derive(Debug, thiserror::Error)]
pub enum NodeAssetReadError {
    #[error("Asset {asset_id} is not a Node asset source.")]
    NotNodeAsset { asset_id: String },
    #[error("Node asset source '{source_path}' was not found.")]
    SourceNotFound { source_path: String },
    #[error("Failed to read {}: {source}", path.display())]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Failed to parse {}: {source}", path.display())]
    ParseFile {
        path: PathBuf,
        #[source]
        source: Box<acacia_node::NodeError>,
    },
}

pub fn read_node_asset_nodes(project_path: &str, asset: &AssetEntry) -> Result<Vec<Node>, NodeAssetReadError> {
    let (_, node_file) = read_node_asset(project_path, asset)?;
    Ok(node_file.nodes.into_iter().map(Node::from_node_data).collect())
}

pub fn read_node_asset(
    project_path: &str,
    asset: &AssetEntry,
) -> Result<(PathBuf, acacia_node::NodeFile), NodeAssetReadError> {
    let source = node_asset_source_path(&asset.path).ok_or_else(|| NodeAssetReadError::NotNodeAsset {
        asset_id: asset.id.clone(),
    })?;
    let source_file = project_source_file(project_path, &source).ok_or_else(|| NodeAssetReadError::SourceNotFound {
        source_path: source.clone(),
    })?;
    let content = std::fs::read_to_string(&source_file).map_err(|source| NodeAssetReadError::ReadFile {
        path: source_file.clone(),
        source,
    })?;
    let node_file = acacia_node::parse_node_file(&content).map_err(|source| NodeAssetReadError::ParseFile {
        path: source_file.clone(),
        source: Box::new(source),
    })?;
    Ok((source_file, node_file))
}

/// Whether `path` names a decodable image (matches the workspace `image`
/// features). The subasset fragment, if any, is ignored.
pub fn is_image_path(path: &str) -> bool {
    let path = path.split('#').next().unwrap_or(path);
    matches!(
        path.rsplit('.').next().map(str::to_ascii_lowercase).as_deref(),
        Some("png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr")
    )
}
