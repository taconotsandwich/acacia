use super::options::ReferenceOptionRow;
use crate::asset_tree::{self, FolderNode};
use crate::data_fields::data_type_label;
use crate::state::{AssetEntry, AssetLifecycleState, EditorPanelSnapshot};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderRow {
    pub path: String,
    pub name: String,
    pub depth: i32,
    pub asset_count: i32,
    pub selected: bool,
}

/// Map an asset `kind` (the registry type name, or a path-inferred kind like
/// "Image") to a Heroicon token. The token names a vendored icon the
/// Slint `Icons.kind-icon` dispatch resolves to an image; classification lives
/// here so it is unit-tested without a window. Every unmatched kind — including
/// sub-asset kinds with no clean metaphor — falls back to the generic "document"
/// glyph rather than stretching an icon. Registry kinds are matched exactly, as
/// the `acacia.<crate>.<type>` ids they are.
pub fn asset_kind_icon(kind: &str) -> &'static str {
    match kind {
        // Harvested AcaciaData / ScriptableObject-style data assets (the registry
        // id, or a never-built game file inferred from its extension).
        "acacia.asset.data" | "acaciadata" | "acacia.animation3d.motiondatabase" => "circle-stack",
        // 2D image-family assets: textures, sprites, atlases, raw images.
        "acacia.image.texture" | "acacia.render2d.sprite" | "acacia.render2d.textureatlas" | "Image" => "photo",
        // 3D geometry.
        "acacia.mesh.mesh" | "acacia.asset.model" => "cube",
        // Audio clips.
        "acacia.audio.audioclip" | "Audio" => "musical-note",
        // Sprite and 3D animation clips and timelines read as film; the graph asset
        // stays generic (no clean glyph).
        "acacia.animation2d.spriteanimationclip"
        | "acacia.animation3d.animationclip3d"
        | "acacia.animation3d.montage"
        | acacia_import::TIMELINE_ASSET_TYPE => "film",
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
        // Everything else — text/binary assets, solutions, project files, sub-assets,
        // and any kind without a fitting Heroicon — uses the generic document glyph.
        _ => "document",
    }
}

/// Icon token for an asset row or inspector header. A concrete kind glyph wins
/// over the generic data bucket: animation clips and timelines carry a harvested
/// data type name equal to their kind (e.g. a sprite clip whose `data_type_name` is
/// also "acacia.animation2d.spriteanimationclip"), but must still read as `film`,
/// not the database glyph. Only when the kind has NO glyph of its own — a game
/// data asset registered under its concrete type name, which `asset_kind_icon`
/// cannot enumerate and so falls back to `document` — does the presence of a
/// harvested data type promote the row to the `circle-stack` data bucket.
pub fn asset_icon(asset: &AssetEntry) -> &'static str {
    let source = asset.path.split_once('#').map(|(file, _)| file).unwrap_or(&asset.path);
    if std::path::Path::new(source)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
    {
        return "rectangle-group";
    }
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
pub fn asset_data_type_label(asset: &AssetEntry) -> String {
    match asset.data_type_name.as_deref() {
        Some(type_name) if type_name == asset.kind => format!("{} (Data)", data_type_label(type_name)),
        Some(type_name) => format!("{} ({})", data_type_label(type_name), asset.kind),
        None => String::new(),
    }
}

/// Compact label for object-reference fields. The picker tree shows the asset
/// name as primary text with the containing folder dim beneath it; the inline
/// field itself follows Unity's object-slot convention and shows the same name.
pub fn asset_object_label(asset: &AssetEntry) -> String {
    if !asset.name.trim().is_empty() {
        asset.name.clone()
    } else if !asset.path.trim().is_empty() {
        asset.path.clone()
    } else {
        asset.id.clone()
    }
}

pub fn reference_asset_matches(asset: &AssetEntry, filter: &str) -> bool {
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
pub fn asset_folder_tree_rows(assets: &[&AssetEntry], collapsed: &HashSet<String>) -> Vec<ReferenceOptionRow> {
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
            rows.push(picker_folder_row(folder, expanded, !file_branches.is_empty()));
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

fn picker_folder_row(folder: &FolderNode, expanded: bool, has_subasset_files: bool) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: String::from(folder.name.as_str()),
        value: String::from(folder.path.as_str()),
        path: String::new(),
        kind: String::new(),
        depth: folder.depth,
        is_folder: true,
        expanded,
        has_children: folder.has_children || folder.asset_count > 0 || has_subasset_files,
    }
}

fn file_branch_row(owner: &str, depth: i32, expanded: bool) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: String::from(owner_file_name(owner)),
        value: String::from(owner),
        path: String::new(),
        kind: String::new(),
        depth,
        is_folder: true,
        expanded,
        has_children: true,
    }
}

fn asset_leaf_row(asset: &AssetEntry, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: asset_object_label(asset),
        value: String::from(asset.id.as_str()),
        path: asset_tree::asset_parent_folder(&asset.path),
        kind: String::from(asset.kind.as_str()),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

fn subasset_leaf_row(asset: &AssetEntry, owner: &str, depth: i32) -> ReferenceOptionRow {
    ReferenceOptionRow {
        label: asset_object_label(asset),
        value: String::from(asset.id.as_str()),
        path: String::from(owner_file_name(owner)),
        kind: String::from(asset.kind.as_str()),
        depth,
        is_folder: false,
        expanded: false,
        has_children: false,
    }
}

pub fn search_asset_leaf_row(asset: &AssetEntry) -> ReferenceOptionRow {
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
pub fn filtered_assets_in_folder<'a>(assets: &'a [AssetEntry], folder: &str, filter: &str) -> Vec<&'a AssetEntry> {
    let needle = filter.trim().to_lowercase();
    let mut rows = asset_tree::assets_in_folder(assets, folder, true)
        .into_iter()
        .filter(|asset| {
            needle.is_empty()
                || asset.name.to_lowercase().contains(&needle)
                || asset.path.to_lowercase().contains(&needle)
        })
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

/// The direct child folders of `folder`, the browser's navigation tiles. Only
/// immediate children render as tiles even though the content grid lists the
/// whole subtree; the tree is derived from asset paths, so a folder appears iff
/// some asset lives in it or below it.
pub fn child_folder_nodes(assets: &[AssetEntry], folder: &str) -> Vec<FolderNode> {
    let selected = asset_tree::normalize_folder_arg(folder);
    asset_tree::folder_tree(assets)
        .into_iter()
        .filter(|node| !node.path.is_empty() && asset_tree::asset_parent_folder(&node.path) == selected)
        .collect()
}

pub fn folder_row(node: &FolderNode, selected_folder: &str) -> FolderRow {
    let name = if node.path.is_empty() {
        "Assets".to_string()
    } else {
        node.name.clone()
    };
    FolderRow {
        path: String::from(node.path.as_str()),
        name,
        depth: node.depth,
        asset_count: node.asset_count as i32,
        selected: node.path == selected_folder,
    }
}

pub fn asset_state_label(state: &AssetLifecycleState) -> &'static str {
    match state {
        AssetLifecycleState::Registered => "Registered",
        AssetLifecycleState::Imported => "Imported",
        AssetLifecycleState::ImportStale => "Stale",
        AssetLifecycleState::SourceMissing => "Missing",
    }
}

pub fn selected_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
}

/// The selected-asset strings surfaced in the inspector header (Labels / State /
/// path) and the asset preview. The snapshot
/// has no precomputed `selected_asset_*`, so each is derived here by matching
/// the selected id against the asset list; everything is empty when nothing
/// matches. `labels` joins the asset's normalized labels with ", ".
#[derive(Default)]
pub struct SelectedAssetFields {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub state: String,
    pub labels: String,
}

pub fn selected_asset_fields(snapshot: &EditorPanelSnapshot) -> SelectedAssetFields {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .map(|asset| SelectedAssetFields {
            name: asset.name.clone(),
            kind: asset.kind.clone(),
            path: asset.path.clone(),
            state: asset_state_label(&asset.lifecycle_state).to_string(),
            labels: asset.labels.join(", "),
        })
        .unwrap_or_default()
}

/// Split a comma-separated labels string into individual labels: trim each entry
/// and drop the empties so trailing commas or stray whitespace never produce a
/// blank label. The session normalizes (dedupes/sorts) on its side.
pub fn parse_labels(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_string)
        .collect()
}
