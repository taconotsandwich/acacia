//! Asset browser queries answered from a published snapshot.

use std::collections::BTreeMap;
use std::path::Path;

use acacia_core::AssetId;
use acacia_editor_protocol::routes::AssetsRoute;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::asset_tree::{
    asset_parent_folder, immediate_child_folder, is_user_visible_path, join_asset_folder,
    normalize_folder_arg,
};
use crate::host::{
    asset_by_id, asset_by_path, asset_folder_path_allow_root, asset_preview_dimensions,
    asset_value, importer_descriptor_value, object, object_field, object_list_string_field,
    object_string_field, read_editor_import_manifest, string_arg,
};
use crate::project::{EditorProjectError, project_asset_source_revision, read_project_asset_bytes};
use crate::state::EditorPanelSnapshot;

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: AssetsRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        AssetsRoute::AssetsTileset3DGetTiles => tileset_tiles(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetFolders => asset_folders(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetAssets => assets_in_folder(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetAsset => asset_by_id_route(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetAssetAtPath => asset_at_path(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetPath => asset_path(snapshot, request),
        AssetsRoute::AssetsEditorAssetsReadBytes => asset_bytes(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetSourceRevision => {
            asset_source_revision(snapshot, request)
        }
        AssetsRoute::AssetsEditorAssetsSearch => search_assets(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetPreview => asset_preview(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetDependencies => asset_dependencies(snapshot, request),
        AssetsRoute::AssetsEditorAssetsGetLabels => asset_labels(snapshot, request),
        AssetsRoute::AssetsAssetImporterRegistryGetImporters => importer_registry(snapshot),
        _ => return None,
    })
}

pub(in crate::host) fn asset_at_path(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let path = match string_arg(request, "path") {
        Ok(path) => path,
        Err(response) => return response,
    };
    EditorHostResponse::success(asset_by_path(snapshot, &path).map(asset_value))
}

pub(in crate::host) fn asset_by_id_route(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(asset) = asset_by_id(snapshot, &id) else {
        return missing_asset_response(&id);
    };
    EditorHostResponse::success(Some(asset_value(asset)))
}

pub(in crate::host) fn assets_in_folder(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let folder = match string_arg(request, "folder") {
        Ok(folder) => normalize_folder_arg(&folder),
        Err(response) => return response,
    };
    let assets = snapshot
        .assets
        .iter()
        .filter(|asset| asset_parent_folder(&asset.path) == folder)
        .cloned()
        .map(asset_value)
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(assets)))
}

pub(in crate::host) fn asset_folders(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let folder = match string_arg(request, "path") {
        Ok(folder) => normalize_folder_arg(&folder),
        Err(response) => return response,
    };
    let mut folders = BTreeMap::<String, (u64, u64)>::new();
    if let Ok(parent_path) = asset_folder_path_allow_root(snapshot, &folder)
        && let Ok(entries) = std::fs::read_dir(parent_path)
    {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let name = entry.file_name().to_string_lossy().to_string();
                let child = join_asset_folder(&folder, &name);
                if !is_user_visible_path(&child) {
                    continue;
                }
                folders.entry(child).or_default();
            }
        }
    }
    for asset in &snapshot.assets {
        if !is_user_visible_path(&asset.path) {
            continue;
        }
        let parent = asset_parent_folder(&asset.path);
        if parent == folder {
            continue;
        }
        if let Some(child) = immediate_child_folder(&folder, &parent) {
            folders.entry(child).or_default().1 += 1;
        }
    }
    for asset in &snapshot.assets {
        if !is_user_visible_path(&asset.path) {
            continue;
        }
        let parent = asset_parent_folder(&asset.path);
        if let Some((asset_count, _)) = folders.get_mut(&parent) {
            *asset_count += 1;
        }
    }
    EditorHostResponse::success(Some(EditorHostValue::List(
        folders
            .into_iter()
            .map(|(path, (asset_count, child_count))| {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                object([
                    ("path", path.into()),
                    ("name", name.into()),
                    ("assetCount", asset_count.into()),
                    ("childFolderCount", child_count.into()),
                ])
            })
            .collect(),
    )))
}

pub(in crate::host) fn search_assets(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let query = request.arguments.get("query");
    let text = query
        .and_then(object_field)
        .and_then(|fields| object_string_field(fields, "text"))
        .unwrap_or_default()
        .to_lowercase();
    let folder = query
        .and_then(object_field)
        .and_then(|fields| object_string_field(fields, "folder"))
        .map(|folder| normalize_folder_arg(&folder));
    let type_name = query
        .and_then(object_field)
        .and_then(|fields| object_string_field(fields, "typeName"));
    let assets = snapshot
        .assets
        .iter()
        .filter(|asset| {
            text.is_empty()
                || asset.name.to_lowercase().contains(&text)
                || asset.path.to_lowercase().contains(&text)
        })
        .filter(|asset| {
            folder.as_ref().is_none_or(|folder| {
                asset.path == *folder || asset.path.starts_with(&format!("{folder}/"))
            })
        })
        .filter(|asset| {
            type_name
                .as_ref()
                .is_none_or(|type_name| &asset.kind == type_name)
        })
        .filter(|asset| {
            let labels = query
                .and_then(object_field)
                .and_then(|fields| object_list_string_field(fields, "labels"));
            labels
                .as_ref()
                .is_none_or(|labels| labels.iter().all(|label| asset.labels.contains(label)))
        })
        .cloned()
        .map(asset_value)
        .collect::<Vec<_>>();
    EditorHostResponse::success(Some(object([
        ("totalCount", (assets.len() as u64).into()),
        ("assets", EditorHostValue::List(assets)),
    ])))
}

pub(in crate::host) fn asset_preview(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(asset) = asset_by_id(snapshot, &id) else {
        return missing_asset_response(&id);
    };
    let dimensions = match asset_preview_dimensions(snapshot, &asset) {
        Ok(dimensions) => dimensions,
        Err(response) => return response,
    };
    let (width, height) = dimensions.unwrap_or((0, 0));
    EditorHostResponse::success(Some(object([
        ("asset", id.into()),
        ("width", u64::from(width).into()),
        ("height", u64::from(height).into()),
        ("texture", EditorHostValue::Null),
    ])))
}

pub(in crate::host) fn asset_dependencies(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    if asset_by_id(snapshot, &id).is_none() {
        return missing_asset_response(&id);
    }
    let Ok(asset_id) = id.parse::<AssetId>() else {
        return EditorHostResponse::error(
            EditorHostErrorKind::Asset,
            format!("Asset '{id}' has an invalid id."),
        );
    };
    let (direct_dependencies, referenced_by) = match read_editor_import_manifest(snapshot) {
        Ok(manifest) => (
            manifest
                .dependencies_of(asset_id)
                .into_iter()
                .map(|id| EditorHostValue::String(id.to_string()))
                .collect(),
            manifest
                .dependents_of(asset_id)
                .into_iter()
                .map(|id| EditorHostValue::String(id.to_string()))
                .collect(),
        ),
        Err(err) => {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Failed to read asset dependency manifest: {err}"),
            );
        }
    };
    EditorHostResponse::success(Some(object([
        ("asset", id.into()),
        (
            "directDependencies",
            EditorHostValue::List(direct_dependencies),
        ),
        ("referencedBy", EditorHostValue::List(referenced_by)),
    ])))
}

pub(in crate::host) fn asset_labels(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(asset) = asset_by_id(snapshot, &id) else {
        return missing_asset_response(&id);
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        asset
            .labels
            .into_iter()
            .map(EditorHostValue::String)
            .collect(),
    )))
}

pub(in crate::host) fn asset_path(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(asset) = snapshot.assets.iter().find(|asset| asset.id == id) else {
        return missing_asset_response(&id);
    };
    EditorHostResponse::success(Some(asset.path.clone().into()))
}

/// The source file of an asset, read from the snapshot's project, as a
/// standard base64 string.
pub(in crate::host) fn asset_bytes(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    match read_project_asset_bytes(Path::new(&snapshot.project_path), &id) {
        Ok(bytes) => EditorHostResponse::success(Some(BASE64.encode(bytes).into())),
        Err(EditorProjectError::AssetNotFound(_)) => missing_asset_response(&id),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::Project, error.to_string()),
    }
}

/// The revision of an asset's source file, read from the snapshot's project.
pub(in crate::host) fn asset_source_revision(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let id = match string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    match project_asset_source_revision(Path::new(&snapshot.project_path), &id) {
        Ok(revision) => EditorHostResponse::success(Some(revision.to_string().into())),
        Err(EditorProjectError::AssetNotFound(_)) => missing_asset_response(&id),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::Project, error.to_string()),
    }
}

fn missing_asset_response(id: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::Asset,
        format!("Asset '{id}' was not found."),
    )
}

/// The importer catalog of the open project.
///
/// The session publishes the catalog's importer metadata into the snapshot, so
/// this only shapes it; a catalog that could not be read arrives as the error
/// text the import service produced.
pub(in crate::host) fn importer_registry(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    if snapshot.project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
    }
    match &snapshot.asset_importers {
        Ok(importers) => EditorHostResponse::success(Some(EditorHostValue::List(
            importers
                .iter()
                .cloned()
                .map(importer_descriptor_value)
                .collect(),
        ))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::Project, message.clone()),
    }
}

#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "tileset.rs"]
mod tileset;

pub(in crate::host) fn tileset_tiles(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    #[cfg(feature = "editor-package-acacia-tilemap3d")]
    {
        tileset::answer(snapshot, request)
    }
    #[cfg(not(feature = "editor-package-acacia-tilemap3d"))]
    {
        let _ = (snapshot, request);
        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            "This editor build does not include engine package 'acacia-tilemap3d'.",
        )
    }
}
