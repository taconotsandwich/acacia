use std::path::{Path, PathBuf};

use acacia_asset::{project_import_manifest_path, ImportManifest};

use crate::{
    host::{EditorHostErrorKind, EditorHostResponse},
    state::{AssetEntry, EditorPanelSnapshot},
};

pub(crate) fn asset_by_path(snapshot: &EditorPanelSnapshot, path: &str) -> Option<AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .cloned()
}

pub(crate) fn asset_by_id(snapshot: &EditorPanelSnapshot, id: &str) -> Option<AssetEntry> {
    snapshot.assets.iter().find(|asset| asset.id == id).cloned()
}

pub(crate) fn asset_preview_dimensions(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Option<(u32, u32)>, EditorHostResponse> {
    if !is_preview_image_path(&asset.path) {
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

pub(crate) fn is_preview_image_path(path: &str) -> bool {
    let path = path.split('#').next().unwrap_or(path);
    matches!(
        path.rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr")
    )
}

pub(crate) fn asset_source_file(snapshot: &EditorPanelSnapshot, asset_path: &str) -> PathBuf {
    PathBuf::from(&snapshot.project_path).join(asset_path.split('#').next().unwrap_or(asset_path))
}

pub(crate) fn read_editor_import_manifest(
    snapshot: &EditorPanelSnapshot,
) -> Result<ImportManifest, Box<dyn std::error::Error>> {
    if snapshot.project_path.is_empty() {
        return Ok(ImportManifest::new());
    }
    for manifest_path in [
        project_import_manifest_path(Path::new(&snapshot.project_path)),
        // Legacy location the pre-fix `acacia import-model` wrote to; kept so
        // assets imported by older CLI builds still read as imported.
        PathBuf::from(&snapshot.project_path).join(".acacia-cache/import.manifest"),
    ] {
        if !manifest_path.exists() {
            continue;
        }
        let contents = std::fs::read_to_string(manifest_path)?;
        return Ok(ImportManifest::from_toml(&contents)?);
    }
    Ok(ImportManifest::new())
}

pub(crate) fn asset_folder_path(
    snapshot: &EditorPanelSnapshot,
    folder: &str,
) -> Result<PathBuf, EditorHostResponse> {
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
    Ok(PathBuf::from(&snapshot.project_path)
        .join("assets")
        .join(folder))
}
