use std::collections::BTreeMap;

use acacia_core::AssetId;

use crate::{
    asset_tree::{
        asset_parent_folder, immediate_child_folder, is_user_visible_path, join_asset_folder,
        normalize_folder_arg,
    },
    host::{
        asset_by_id, asset_by_path, asset_folder_path_allow_root, asset_preview_dimensions,
        asset_value, object, object_field, object_list_string_field, object_string_field,
        read_editor_import_manifest, string_arg, EditorHost, EditorHostErrorKind,
        EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
};

pub(super) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Assets.EditorAssets.GetFolders" => Some(host.asset_folders_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetAssets" => Some(host.assets_in_folder_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetAsset" => Some(host.asset_by_id_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => {
            Some(host.asset_at_path_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.GetPath" => Some(host.asset_path_route(request)),
        "Acacia.Editor.Assets.EditorAssets.Search" => Some(host.search_assets_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetPreview" => Some(host.asset_preview_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetDependencies" => {
            Some(host.asset_dependencies_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.GetLabels" => Some(host.asset_labels_route(request)),
        _ => None,
    }
}

impl EditorHost {
    pub(super) fn asset_at_path_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        EditorHostResponse::success(asset_by_path(&self.service.snapshot(), &path).map(asset_value))
    }

    pub(super) fn asset_by_id_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let Some(asset) = asset_by_id(&self.service.snapshot(), &id) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(asset_value(asset)))
    }

    pub(super) fn assets_in_folder_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let folder = match string_arg(request, "folder") {
            Ok(folder) => normalize_folder_arg(&folder),
            Err(response) => return response,
        };
        let assets = self
            .service
            .snapshot()
            .assets
            .into_iter()
            .filter(|asset| asset_parent_folder(&asset.path) == folder)
            .map(asset_value)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(assets)))
    }

    pub(super) fn asset_folders_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let folder = match string_arg(request, "path") {
            Ok(folder) => normalize_folder_arg(&folder),
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let mut folders = BTreeMap::<String, (u64, u64)>::new();
        if let Ok(parent_path) = asset_folder_path_allow_root(&snapshot, &folder) {
            if let Ok(entries) = std::fs::read_dir(parent_path) {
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

    pub(super) fn search_assets_route(
        &mut self,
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
        let assets = self
            .service
            .snapshot()
            .assets
            .into_iter()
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
            .map(asset_value)
            .collect::<Vec<_>>();
        EditorHostResponse::success(Some(object([
            ("totalCount", (assets.len() as u64).into()),
            ("assets", EditorHostValue::List(assets)),
        ])))
    }

    pub(super) fn asset_preview_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(asset) = asset_by_id(&snapshot, &id) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        let dimensions = match asset_preview_dimensions(&snapshot, &asset) {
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

    pub(super) fn asset_dependencies_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        if asset_by_id(&snapshot, &id).is_none() {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        }
        let Ok(asset_id) = id.parse::<AssetId>() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' has an invalid id."),
            );
        };
        let manifest = read_editor_import_manifest(&snapshot);
        let (direct_dependencies, referenced_by) = match manifest {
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

    pub(super) fn asset_labels_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let Some(asset) = asset_by_id(&self.service.snapshot(), &id) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(EditorHostValue::List(
            asset
                .labels
                .into_iter()
                .map(EditorHostValue::String)
                .collect(),
        )))
    }

    pub(super) fn asset_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let Some(asset) = self
            .service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(asset.path.into()))
    }
}
