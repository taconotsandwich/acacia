use super::{vec_model, PanelSurfaces};
use crate::{AssetRow, FolderRow};
use acacia_editor::asset_tree;
use acacia_editor::authoring_source::is_image_path;
use acacia_editor::presentation::assets::{
    asset_icon, asset_state_label, child_folder_nodes, filtered_assets_in_folder, folder_row,
};
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use acacia_editor_host::thumbnails::{is_video_asset, ThumbnailCache};
use slint::SharedString;

/// Build the grid model for the assets in the current browser folder, honoring
/// the active search text, sorted by name, with a thumbnail per asset.
pub(super) fn set_assets(
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
    thumbs: &ThumbnailCache<slint::Image>,
) {
    let panel = surfaces.assets();
    let view = &snapshot.presentation.assets;
    panel.set_asset_filter(view.filter.as_str().into());
    panel.set_assets_list_view(view.is_list());
    panel.set_asset_thumb_zoom(view.zoom());
    let assets = filtered_assets_in_folder(
        &snapshot.assets,
        &snapshot.asset_browser_folder,
        &view.filter,
    );
    let rows = assets
        .into_iter()
        .map(|asset| {
            asset_row(
                asset,
                &snapshot.selected_asset_id,
                thumbs,
                &snapshot.project_path,
            )
        })
        .collect::<Vec<_>>();
    panel.set_asset_rows(vec_model(rows));
}

pub(super) fn set_folders(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.assets();
    let rows = asset_tree::folder_tree(&snapshot.assets)
        .iter()
        .map(|node| folder_row(node, &snapshot.asset_browser_folder).into())
        .collect::<Vec<FolderRow>>();
    panel.set_folder_rows(vec_model(rows));
}

pub(super) fn set_asset_child_folders(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.assets();
    if !snapshot.presentation.assets.filter.trim().is_empty() {
        panel.set_asset_child_folder_rows(vec_model(Vec::<FolderRow>::new()));
        return;
    }
    let rows = child_folder_nodes(&snapshot.assets, &snapshot.asset_browser_folder)
        .iter()
        .map(|node| folder_row(node, "").into())
        .collect::<Vec<FolderRow>>();
    panel.set_asset_child_folder_rows(vec_model(rows));
}

pub(super) fn set_asset_browser_folder(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.assets();
    panel.set_asset_browser_folder(SharedString::from(snapshot.asset_browser_folder.as_str()));
}

pub(super) fn asset_row(
    asset: &AssetEntry,
    selected_asset_id: &str,
    thumbs: &ThumbnailCache<slint::Image>,
    project_path: &str,
) -> AssetRow {
    let has_thumbnail = is_image_path(&asset.path)
        || is_video_asset(&asset.kind, &asset.path)
        || thumbs.has_render(&asset.id, &asset.import_action_sha256);
    AssetRow {
        id: SharedString::from(asset.id.as_str()),
        name: SharedString::from(asset.name.as_str()),
        kind: SharedString::from(asset.kind.as_str()),
        state: SharedString::from(asset_state_label(&asset.lifecycle_state)),
        path: SharedString::from(asset.path.as_str()),
        thumbnail: thumbs.thumbnail_for(asset, project_path),
        icon: SharedString::from(asset_icon(asset)),
        has_thumbnail,
        selected: !selected_asset_id.is_empty() && asset.id == selected_asset_id,
    }
}
