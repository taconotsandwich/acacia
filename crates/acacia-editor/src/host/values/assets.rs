use std::path::{Path, PathBuf};

use acacia_asset::{ImportManifest, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;

use crate::{
    host::list_string_arg,
    state::{AssetEntry, EditorPanelSnapshot},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, build::refuse_command_line_arguments,
};

/// An asset import as a route asks for it.
pub struct AssetImportRequest {
    pub paths: Vec<String>,
    pub force: bool,
}

pub fn asset_import_request(request: &EditorHostRequest) -> Result<AssetImportRequest, EditorHostResponse> {
    refuse_command_line_arguments(
        acacia_editor_protocol::routes::api::PROJECT_IMPORT,
        &request.arguments,
        &["target", "role", "source", "publishBaseline", "importCacheRetry"],
    )
    .map_err(|error| EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string()))?;
    let paths = list_string_arg(request, "paths")?;
    if paths.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires at least one path in 'paths'.", request.api),
        ));
    }
    Ok(AssetImportRequest {
        paths,
        force: request
            .arguments
            .get("force")
            .and_then(EditorHostValue::as_bool)
            .unwrap_or(false),
    })
}

/// What a finished import reports: the asset of each requested path, in order.
pub fn asset_import_report(assets: &[AssetId]) -> serde_json::Value {
    serde_json::json!({ "assetIds": assets.iter().map(AssetId::to_string).collect::<Vec<_>>() })
}

pub(crate) fn asset_by_path(snapshot: &EditorPanelSnapshot, path: &str) -> Option<AssetEntry> {
    snapshot.assets.iter().find(|asset| asset.path == path).cloned()
}

pub(crate) fn asset_by_id(snapshot: &EditorPanelSnapshot, id: &str) -> Option<AssetEntry> {
    snapshot.assets.iter().find(|asset| asset.id == id).cloned()
}

pub(crate) fn asset_preview_dimensions(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Option<(u32, u32)>, EditorHostResponse> {
    if !crate::authoring_source::is_image_path(&asset.path) {
        return Ok(None);
    }
    if snapshot.project_path.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::Project,
            "No project is open.",
        ));
    }
    let path = asset_source_file(snapshot, &asset.path);
    image::image_dimensions(&path).map(Some).map_err(|err| {
        EditorHostResponse::error(
            EditorHostErrorKind::Asset,
            format!(
                "Preview image '{}' could not be read at '{}': {err}",
                asset.path,
                path.display()
            ),
        )
    })
}

pub(crate) fn asset_source_file(snapshot: &EditorPanelSnapshot, asset_path: &str) -> PathBuf {
    PathBuf::from(&snapshot.project_path).join(asset_path.split('#').next().unwrap_or(asset_path))
}

pub(crate) fn read_editor_import_manifest(
    snapshot: &EditorPanelSnapshot,
) -> Result<ImportManifest, Box<dyn std::error::Error>> {
    if snapshot.project_path.is_empty() {
        return Ok(ImportManifest::new(ImportTarget::default()));
    }
    let project_root = Path::new(&snapshot.project_path);
    let target = ImportTarget::default();
    let store = ProjectImportStore::open(project_root)?;
    Ok(store
        .manifest(&target)
        .cloned()
        .unwrap_or_else(|| ImportManifest::new(target)))
}

pub(crate) fn asset_folder_path(snapshot: &EditorPanelSnapshot, folder: &str) -> Result<PathBuf, EditorHostResponse> {
    if folder.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Asset folder path cannot be empty.",
        ));
    }
    asset_folder_path_allow_root(snapshot, folder)
}

pub(crate) fn asset_folder_path_allow_root(
    snapshot: &EditorPanelSnapshot,
    folder: &str,
) -> Result<PathBuf, EditorHostResponse> {
    if snapshot.project_path.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::Project,
            "No project is open.",
        ));
    }
    if folder
        .split('/')
        .any(|part| !part.is_empty() && (part == "." || part == ".."))
    {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Invalid asset folder path '{folder}'."),
        ));
    }
    Ok(PathBuf::from(&snapshot.project_path).join("assets").join(folder))
}
