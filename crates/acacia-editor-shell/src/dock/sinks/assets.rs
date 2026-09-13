use std::collections::{BTreeMap, HashSet};

use acacia_editor::asset_tree::{self, FolderNode};
use acacia_editor::state::{AssetEntry, AssetLifecycleState, EditorPanelSnapshot};
use slint::SharedString;

use super::{vec_model, PanelSurfaces};
use crate::thumbnails::{is_video_asset, ThumbnailCache};
use crate::{AssetRow, FolderRow, ReferenceOptionRow};
use acacia_editor::authoring_source::is_image_path;

/// Map an asset `kind` (the registry type name, or a path-inferred kind like
/// "Image") to a Heroicon token. The token names a vendored icon the
/// Slint `Icons.kind-icon` dispatch resolves to an image; classification lives
/// here so it is unit-tested without a window. Every unmatched kind — including
/// sub-asset kinds with no clean metaphor — falls back to the generic "document"
/// glyph rather than stretching an icon. Registry kinds are matched exactly, as
/// the `acacia.<crate>.<type>` ids they are.
pub(crate) fn asset_kind_icon(kind: &str) -> &'static str {
    match kind {
        // Harvested AcaciaData / ScriptableObject-style data assets (the registry
        // id, or a never-built game file inferred from its extension).
        "acacia.asset.data" | "acaciadata" => "circle-stack",
        // 2D image-family assets: textures, sprites, atlases, raw images.
        "acacia.image.texture"
        | "acacia.render2d.sprite"
        | "acacia.render2d.textureatlas"
        | "Image" => "photo",
        // 3D geometry.
        "acacia.mesh.mesh" | "acacia.asset.model" => "cube",
        // Audio clips.
        "acacia.audio.audioclip" | "Audio" => "musical-note",
        // Animation clips (2D/3D) and timelines read as film; the graph asset
        // stays generic (no clean glyph).
        "acacia.animation2d.animationclip2d"
        | "acacia.animation3d.animationclip3d"
        | "Timeline" => "film",
        // Video clips.
        "acacia.video.videoclip" => "video-camera",
        // Material assets identified by the authoring kind an asset-ref field asks for.
        "Material" => "swatch",
        // Node files: a project's instantiable Node documents.
        "acacia.node.nodeasset" => "globe-alt",
        // C# scripts.
        "acacia.asset.script" => "document-text",
        // Tile data: tilesets and per-tile map data.
        "acacia.tilemap.tileset" | "acacia.tilemap.tiledata" => "map",
        // UI documents.
        "acacia.uicore.compileduidocument" => "rectangle-group",
        // Everything else — text/binary assets, solutions, project files, sub-assets,
        // and any kind without a fitting Heroicon — uses the generic document glyph.
        _ => "document",
    }
}

/// Icon token for an asset row or inspector header. A concrete kind glyph wins
/// over the generic data bucket: animation clips and timelines carry a harvested
/// data type name equal to their kind (e.g. a 2D clip whose `data_type_name` is
/// also "acacia.animation2d.animationclip2d"), but must still read as `film`,
/// not the database glyph. Only when the kind has NO glyph of its own — a game
/// data asset registered under its concrete type name, which `asset_kind_icon`
/// cannot enumerate and so falls back to `document` — does the presence of a
/// harvested data type promote the row to the `circle-stack` data bucket.
pub(super) fn asset_icon(asset: &AssetEntry) -> &'static str {
    let kind_icon = asset_kind_icon(&asset.kind);
    if kind_icon == "document" && asset.data_type_name.is_some() {
        "circle-stack"
    } else {
        kind_icon
    }
}

/// Display label for a data asset's concrete type, Unity's ScriptableObject
/// class line: "WeaponStatsData (Data)" when the registry kind IS the type
/// name; otherwise "WeaponStatsData (Kind)". Empty for non-data assets.
pub(super) fn asset_data_type_label(asset: &AssetEntry) -> String {
    match asset.data_type_name.as_deref() {
        Some(type_name) if type_name == asset.kind => format!("{type_name} (Data)"),
        Some(type_name) => format!("{type_name} ({})", asset.kind),
        None => String::new(),
    }
}

/// Compact label for object-reference fields. The picker tree shows the asset
/// name as primary text with the containing folder dim beneath it; the inline
/// field itself follows Unity's object-slot convention and shows the same name.
pub(super) fn asset_object_label(asset: &AssetEntry) -> String {
    if !asset.name.trim().is_empty() {
        asset.name.clone()
    } else if !asset.path.trim().is_empty() {
        asset.path.clone()
    } else {
        asset.id.clone()
    }
}

pub(super) fn reference_asset_matches(asset: &AssetEntry, filter: &str) -> bool {
    filter.is_empty()
        || asset_object_label(asset).to_lowercase().contains(filter)
        || asset.path.to_lowercase().contains(filter)
        || asset.kind.to_lowercase().contains(filter)
        || asset
            .data_type_name
            .as_deref()
            .map(|data_type| data_type.to_lowercase().contains(filter))
            .unwrap_or(false)
}

/// Build the collapsible folder-tree rows for the asset picker from the already
/// kind-filtered candidate set.
pub(super) fn asset_folder_tree_rows(
    assets: &[&AssetEntry],
    collapsed: &HashSet<String>,
) -> Vec<ReferenceOptionRow> {
    let owned: Vec<AssetEntry> = assets.iter().map(|asset| (*asset).clone()).collect();
    let subassets = subassets_by_owner(&owned);
    let mut tree_input: Vec<AssetEntry> = owned
        .iter()
        .filter(|asset| asset_path_is_top_level(&asset.path))
        .cloned()
        .collect();
    tree_input.extend(
        subassets
            .keys()
            .map(|owner| AssetEntry::new(String::new(), String::new(), String::new(), owner)),
    );
    let tree = asset_tree::folder_tree(&tree_input);

    let mut rows = Vec::new();
    for folder in &tree {
        if !folder_chain_visible(&folder.path, collapsed) {
            continue;
        }
        let expanded = folder.path.is_empty() || !collapsed.contains(&folder.path);
        let mut file_branches: Vec<&String> = subassets
            .keys()
            .filter(|owner| asset_tree::asset_parent_folder(owner) == folder.path)
            .collect();
        file_branches.sort_by(|a, b| owner_file_name(a).cmp(owner_file_name(b)));
        if !folder.path.is_empty() {
            rows.push(picker_folder_row(
                folder,
                expanded,
                !file_branches.is_empty(),
            ));
        }
        if expanded {
            let mut direct = asset_tree::assets_in_folder(&owned, &folder.path, false);
            direct.sort_by_key(|asset| asset_object_label(asset));
            let leaf_depth = folder.depth + 1;
            rows.extend(direct.iter().map(|asset| asset_leaf_row(asset, leaf_depth)));
            for owner in file_branches {
                let file_expanded = !collapsed.contains(owner);
                rows.push(file_branch_row(owner, leaf_depth, file_expanded));
                if file_expanded {
                    let mut leaves = subassets.get(owner).cloned().unwrap_or_default();
                    leaves.sort_by_key(asset_object_label);
                    rows.extend(
                        leaves
                            .iter()
                            .map(|asset| subasset_leaf_row(asset, owner, leaf_depth + 1)),
                    );
                }
            }
        }
    }
    rows
}

fn subassets_by_owner(assets: &[AssetEntry]) -> BTreeMap<String, Vec<AssetEntry>> {
    let mut owners: BTreeMap<String, Vec<AssetEntry>> = BTreeMap::new();
    for asset in assets {
        if asset_path_is_top_level(&asset.path) {
            continue;
        }
        owners
            .entry(asset_owner_file(&asset.path))
            .or_default()
            .push(asset.clone());
    }
    owners
}

fn asset_path_is_top_level(path: &str) -> bool {
    !path.contains('#')
}

fn asset_owner_file(path: &str) -> String {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    source.trim_start_matches("assets/").to_string()
}

fn owner_file_name(owner: &str) -> &str {
    owner.rsplit('/').next().unwrap_or(owner)
}

fn folder_chain_visible(path: &str, collapsed: &HashSet<String>) -> bool {
    if path.is_empty() {
        return true;
    }
    let mut parent = asset_tree::asset_parent_folder(path);
    while !parent.is_empty() {
        if collapsed.contains(&parent) {
            return false;
        }
        parent = asset_tree::asset_parent_folder(&parent);
    }
    true
}

fn picker_folder_row(
    folder: &FolderNode,
    expanded: bool,
    has_subasset_files: bool,
) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(folder.name.as_str()),
        value: SharedString::from(folder.path.as_str()),
        path: SharedString::new(),
        kind: SharedString::new(),
        depth: folder.depth,
        is_folder: true,
        expanded,
        has_children: folder.has_children || folder.asset_count > 0 || has_subasset_files,
    }
}

fn file_branch_row(owner: &str, depth: i32, expanded: bool) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(owner_file_name(owner)),
        value: SharedString::from(owner),
        path: SharedString::new(),
        kind: SharedString::new(),
        depth,
        is_folder: true,
        expanded,
        has_children: true,
    }
}

fn asset_leaf_row(asset: &AssetEntry, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(asset_object_label(asset)),
        value: SharedString::from(asset.id.as_str()),
        path: SharedString::from(asset_tree::asset_parent_folder(&asset.path)),
        kind: SharedString::from(asset.kind.as_str()),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

fn subasset_leaf_row(asset: &AssetEntry, owner: &str, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: SharedString::from(asset_object_label(asset)),
        value: SharedString::from(asset.id.as_str()),
        path: SharedString::from(owner_file_name(owner)),
        kind: SharedString::from(asset.kind.as_str()),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

pub(super) fn search_asset_leaf_row(asset: &AssetEntry) -> ReferenceOptionRow {
    if asset_path_is_top_level(&asset.path) {
        asset_leaf_row(asset, 0)
    } else {
        subasset_leaf_row(asset, &asset_owner_file(&asset.path), 0)
    }
}

/// Select the assets shown in the browser content pane for `folder`, honoring
/// `filter`. Both the browse (empty filter) and search paths scope to the
/// folder's whole subtree: the content pane lists every asset under `folder`
/// recursively, so the root scope reads as the entire project. Search layers a
/// name/path substring match over that same recursive scope. Folder tiles
/// (see [`child_folder_nodes`]) stay direct children for navigation.
pub(super) fn filtered_assets_in_folder<'a>(
    assets: &'a [AssetEntry],
    folder: &str,
    filter: &str,
) -> Vec<&'a AssetEntry> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return asset_tree::assets_in_folder(assets, folder, true);
    }
    asset_tree::assets_in_folder(assets, folder, true)
        .into_iter()
        .filter(|asset| {
            asset.name.to_lowercase().contains(&needle)
                || asset.path.to_lowercase().contains(&needle)
        })
        .collect()
}

/// Build the grid model for the assets in the current browser folder, honoring
/// the active search text, sorted by name, with a thumbnail per asset.
pub(super) fn set_assets(
    surfaces: &PanelSurfaces,
    snapshot: &EditorPanelSnapshot,
    thumbs: &ThumbnailCache,
) {
    let panel = surfaces.assets();
    let filter = panel.get_asset_filter();
    let mut assets = filtered_assets_in_folder(
        &snapshot.assets,
        &snapshot.asset_browser_folder,
        filter.as_str(),
    );
    assets.sort_by(|a, b| a.name.cmp(&b.name));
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
        .map(|node| folder_row(node, &snapshot.asset_browser_folder))
        .collect::<Vec<_>>();
    panel.set_folder_rows(vec_model(rows));
}

/// The direct child folders of `folder`, the browser's navigation tiles. Only
/// immediate children render as tiles even though the content grid lists the
/// whole subtree; the tree is derived from asset paths, so a folder appears iff
/// some asset lives in it or below it.
pub(super) fn child_folder_nodes(assets: &[AssetEntry], folder: &str) -> Vec<FolderNode> {
    let selected = asset_tree::normalize_folder_arg(folder);
    asset_tree::folder_tree(assets)
        .into_iter()
        .filter(|node| {
            !node.path.is_empty() && asset_tree::asset_parent_folder(&node.path) == selected
        })
        .collect()
}

pub(super) fn set_asset_child_folders(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.assets();
    if !panel.get_asset_filter().trim().is_empty() {
        panel.set_asset_child_folder_rows(vec_model(Vec::<FolderRow>::new()));
        return;
    }
    let rows = child_folder_nodes(&snapshot.assets, &snapshot.asset_browser_folder)
        .iter()
        .map(|node| folder_row(node, ""))
        .collect::<Vec<_>>();
    panel.set_asset_child_folder_rows(vec_model(rows));
}

pub(super) fn set_asset_browser_folder(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.assets();
    panel.set_asset_browser_folder(SharedString::from(snapshot.asset_browser_folder.as_str()));
}

pub(super) fn asset_row(
    asset: &AssetEntry,
    selected_asset_id: &str,
    thumbs: &ThumbnailCache,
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

pub(super) fn folder_row(node: &FolderNode, selected_folder: &str) -> FolderRow {
    let name = if node.path.is_empty() {
        "Assets".to_string()
    } else {
        node.name.clone()
    };
    FolderRow {
        path: SharedString::from(node.path.as_str()),
        name: SharedString::from(name),
        depth: node.depth,
        asset_count: node.asset_count as i32,
        selected: node.path == selected_folder,
    }
}

pub(super) fn asset_state_label(state: &AssetLifecycleState) -> &'static str {
    match state {
        AssetLifecycleState::Registered => "Registered",
        AssetLifecycleState::Imported => "Imported",
        AssetLifecycleState::ImportStale => "Stale",
        AssetLifecycleState::SourceMissing => "Missing",
    }
}
