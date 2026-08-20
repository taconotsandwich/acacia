//! Pure folder-path math shared by the headless asset routes ([`crate::host`])
//! and the editor shell's asset-browser panel.
//!
//! Asset paths are stored relative to the project's `assets/` directory (for
//! example `textures/ui/button.png`). Folders are not stored as entities; they
//! are derived from those paths. These helpers centralize that derivation so
//! the JSON route layer and the snapshot/UI layer cannot drift apart.

use crate::state::AssetEntry;
use std::collections::{BTreeMap, BTreeSet};

/// Canonicalize a user- or route-supplied folder argument to the stored form:
/// no surrounding slashes and no leading `assets/` prefix. `""` is the root.
pub fn normalize_folder_arg(folder: &str) -> String {
    folder
        .trim_matches('/')
        .trim_start_matches("assets/")
        .trim_end_matches('/')
        .to_string()
}

/// The immediate parent folder of an asset (or folder) path, in the same
/// prefix-less stored form as [`normalize_folder_arg`]. Registry paths carry a
/// leading `assets/` (e.g. `assets/meshes/cube.mesh`); it is stripped here so
/// folder matching against a normalized folder argument agrees. Already
/// prefix-less paths are returned unchanged. The root's parent is `""`.
pub fn asset_parent_folder(path: &str) -> String {
    path.trim_start_matches("assets/")
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default()
}

/// Given a `parent` folder and a `candidate` descendant path, return the
/// `parent`'s immediate child folder on the way to `candidate`, or `None` when
/// `candidate` is not under `parent`.
pub fn immediate_child_folder(parent: &str, candidate: &str) -> Option<String> {
    let remainder = if parent.is_empty() {
        candidate
    } else {
        candidate.strip_prefix(&format!("{parent}/"))?
    };
    let child = remainder.split('/').next().unwrap_or_default();
    if child.is_empty() {
        return None;
    }
    Some(if parent.is_empty() {
        child.to_string()
    } else {
        format!("{parent}/{child}")
    })
}

/// Join a folder `name` onto a `parent` folder, normalizing both. Either side
/// being empty (the root) collapses to the other.
pub fn join_asset_folder(parent: &str, name: &str) -> String {
    let parent = normalize_folder_arg(parent);
    let name = normalize_folder_arg(name);
    if parent.is_empty() {
        name
    } else if name.is_empty() {
        parent
    } else {
        format!("{parent}/{name}")
    }
}

/// One node in the derived folder tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderNode {
    /// Stored folder path (`""` for the assets root).
    pub path: String,
    /// Last path segment (`""` for the root; callers render it as "Assets").
    pub name: String,
    /// Nesting level: root is 0, each `/` adds one.
    pub depth: i32,
    /// Assets whose immediate parent folder is this node (non-recursive).
    pub asset_count: u64,
    /// Whether this folder has at least one immediate child folder.
    pub has_children: bool,
}

/// A subasset entry (e.g. `textures/sheet.png#sprite/0`) is not a top-level
/// browser file — it belongs to its source asset. The asset browser shows only
/// top-level assets; subasset drill-in is a later feature.
fn is_top_level(path: &str) -> bool {
    !path.contains('#')
}

/// Whether a registry path belongs in the user-facing Assets tree. Generated
/// caches under dot-prefixed folders (for example `scripts/.acacia-cache/...`)
/// stay importable by id, but should not pollute the folder browser or asset
/// search.
pub fn is_user_visible_path(path: &str) -> bool {
    let normalized = path.trim_start_matches("assets/");
    normalized
        .split('/')
        .filter(|segment| !segment.is_empty())
        .all(|segment| !segment.starts_with('.'))
}

fn is_user_visible_top_level(path: &str) -> bool {
    is_top_level(path) && is_user_visible_path(path)
}

/// Build a pre-order, depth-annotated, sibling-sorted folder tree derived purely
/// from the top-level assets' paths, with an implicit root node at `""`. Empty
/// on-disk directories (no asset under them) do not appear — this is
/// snapshot-only. Subasset entries are ignored.
pub fn folder_tree(assets: &[AssetEntry]) -> Vec<FolderNode> {
    // Every folder path that exists: the parent of each asset plus all of that
    // parent's ancestors, and always the root.
    let mut folders: BTreeSet<String> = BTreeSet::new();
    folders.insert(String::new());
    for asset in assets {
        if !is_user_visible_top_level(&asset.path) {
            continue;
        }
        let parent = asset_parent_folder(&asset.path);
        if parent.is_empty() {
            continue;
        }
        let mut acc = String::new();
        for segment in parent.split('/') {
            if acc.is_empty() {
                acc = segment.to_string();
            } else {
                acc = format!("{acc}/{segment}");
            }
            folders.insert(acc.clone());
        }
    }

    // Direct (non-recursive) asset counts per folder (top-level assets only).
    let mut asset_counts: BTreeMap<String, u64> = BTreeMap::new();
    for asset in assets {
        if !is_user_visible_top_level(&asset.path) {
            continue;
        }
        *asset_counts
            .entry(asset_parent_folder(&asset.path))
            .or_default() += 1;
    }

    // Immediate parent -> sorted children, and the set of folders that have any
    // child (used for the expand affordance).
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut parents_with_children: BTreeSet<String> = BTreeSet::new();
    for folder in &folders {
        if folder.is_empty() {
            continue;
        }
        let parent = asset_parent_folder(folder);
        parents_with_children.insert(parent.clone());
        children.entry(parent).or_default().push(folder.clone());
    }
    for kids in children.values_mut() {
        kids.sort();
    }

    let mut out = Vec::with_capacity(folders.len());
    push_folder(
        "",
        &mut out,
        &children,
        &asset_counts,
        &parents_with_children,
    );
    out
}

fn push_folder(
    path: &str,
    out: &mut Vec<FolderNode>,
    children: &BTreeMap<String, Vec<String>>,
    asset_counts: &BTreeMap<String, u64>,
    parents_with_children: &BTreeSet<String>,
) {
    let depth = if path.is_empty() {
        0
    } else {
        path.split('/').count() as i32
    };
    let name = path.rsplit('/').next().unwrap_or(path).to_string();
    out.push(FolderNode {
        path: path.to_string(),
        name,
        depth,
        asset_count: asset_counts.get(path).copied().unwrap_or(0),
        has_children: parents_with_children.contains(path),
    });
    if let Some(kids) = children.get(path) {
        for kid in kids {
            push_folder(kid, out, children, asset_counts, parents_with_children);
        }
    }
}

/// Top-level assets contained in `folder`. Non-recursive returns only assets
/// whose immediate parent is `folder`; recursive also includes assets in any
/// subfolder (and, for the root, every top-level asset). Subasset entries are
/// excluded.
pub fn assets_in_folder<'a>(
    assets: &'a [AssetEntry],
    folder: &str,
    recursive: bool,
) -> Vec<&'a AssetEntry> {
    let folder = normalize_folder_arg(folder);
    assets
        .iter()
        .filter(|asset| is_user_visible_top_level(&asset.path))
        .filter(|asset| {
            let parent = asset_parent_folder(&asset.path);
            if !recursive {
                return parent == folder;
            }
            if folder.is_empty() {
                return true;
            }
            parent == folder || parent.starts_with(&format!("{folder}/"))
        })
        .collect()
}

/// Whether `folder` still exists in the derived tree: the root always exists,
/// and any other folder exists iff some top-level asset lives in it or below
/// it. Cheaper than building the whole tree just to test membership.
pub fn folder_exists(assets: &[AssetEntry], folder: &str) -> bool {
    let folder = normalize_folder_arg(folder);
    if folder.is_empty() {
        return true;
    }
    assets
        .iter()
        .filter(|asset| is_user_visible_top_level(&asset.path))
        .any(|asset| {
            let parent = asset_parent_folder(&asset.path);
            parent == folder || parent.starts_with(&format!("{folder}/"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(path: &str) -> AssetEntry {
        AssetEntry::new(
            format!("id:{path}"),
            super_name(path),
            "acacia.image.texture",
            path,
        )
    }

    fn super_name(path: &str) -> String {
        path.rsplit('/').next().unwrap_or(path).to_string()
    }

    #[test]
    fn normalize_strips_slashes_and_assets_prefix() {
        assert_eq!(normalize_folder_arg("/assets/textures/ui/"), "textures/ui");
        assert_eq!(normalize_folder_arg(""), "");
        // Pre-existing behavior preserved from host.rs: only a leading
        // `assets/` prefix (with more path following) is stripped; a bare
        // `assets/` trims to `assets`, not the root.
        assert_eq!(normalize_folder_arg("assets/"), "assets");
    }

    #[test]
    fn parent_and_immediate_child() {
        assert_eq!(asset_parent_folder("textures/ui/button.png"), "textures/ui");
        assert_eq!(asset_parent_folder("hero.png"), "");
        // Registry paths carry the `assets/` prefix; it normalizes away so the
        // parent agrees with `normalize_folder_arg` ("assets/meshes" -> "meshes").
        assert_eq!(asset_parent_folder("assets/meshes/cube.mesh"), "meshes");
        assert_eq!(asset_parent_folder("assets/hero.png"), "");
        assert_eq!(
            immediate_child_folder("", "textures/ui"),
            Some("textures".to_string())
        );
        assert_eq!(
            immediate_child_folder("textures", "textures/ui"),
            Some("textures/ui".to_string())
        );
        assert_eq!(immediate_child_folder("textures", "audio/clip"), None);
    }

    #[test]
    fn join_collapses_empties() {
        assert_eq!(join_asset_folder("", "textures"), "textures");
        assert_eq!(join_asset_folder("textures", ""), "textures");
        assert_eq!(join_asset_folder("textures", "ui"), "textures/ui");
    }

    #[test]
    fn folder_tree_is_preorder_depth_annotated_and_counted() {
        // textures/hero.png
        // textures/ui/ok.png
        // textures/ui/cancel.png
        // audio/step.wav
        let assets = vec![
            asset("textures/hero.png"),
            asset("textures/ui/ok.png"),
            asset("textures/ui/cancel.png"),
            asset("audio/step.wav"),
        ];
        let tree = folder_tree(&assets);
        let observed: Vec<(&str, i32, u64, bool)> = tree
            .iter()
            .map(|node| {
                (
                    node.path.as_str(),
                    node.depth,
                    node.asset_count,
                    node.has_children,
                )
            })
            .collect();
        assert_eq!(
            observed,
            vec![
                ("", 0, 0, true),
                ("audio", 1, 1, false),
                ("textures", 1, 1, true),
                ("textures/ui", 2, 2, false),
            ],
            "expected pre-order, depth-annotated, sibling-sorted folders with direct asset counts"
        );
    }

    #[test]
    fn folder_tree_root_only_when_assets_are_flat() {
        let assets = vec![asset("hero.png"), asset("brick.png")];
        let tree = folder_tree(&assets);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].path, "");
        assert_eq!(tree[0].asset_count, 2);
        assert!(!tree[0].has_children);
    }

    #[test]
    fn assets_in_folder_non_recursive_vs_recursive() {
        let assets = vec![
            asset("textures/hero.png"),
            asset("textures/ui/ok.png"),
            asset("audio/step.wav"),
        ];
        let direct: Vec<&str> = assets_in_folder(&assets, "textures", false)
            .iter()
            .map(|a| a.path.as_str())
            .collect();
        assert_eq!(direct, vec!["textures/hero.png"]);

        let recursive: Vec<&str> = assets_in_folder(&assets, "textures", true)
            .iter()
            .map(|a| a.path.as_str())
            .collect();
        assert_eq!(recursive, vec!["textures/hero.png", "textures/ui/ok.png"]);

        // Root: non-recursive shows only flat assets; recursive shows all.
        assert_eq!(assets_in_folder(&assets, "", false).len(), 0);
        assert_eq!(assets_in_folder(&assets, "", true).len(), 3);

        // The `assets/` prefix and surrounding slashes normalize.
        assert_eq!(
            assets_in_folder(&assets, "/assets/textures/", false).len(),
            1
        );
    }

    #[test]
    fn subasset_entries_are_excluded_from_tree_and_listing() {
        // A top-level sheet plus several of its subasset entries (with `#`).
        let assets = vec![
            asset("textures/sheet.png"),
            asset("textures/sheet.png#sprite/0"),
            asset("textures/sheet.png#sprite/1"),
            asset("textures/sheet.png#atlas"),
        ];
        // No spurious "textures/sheet.png#sprite" folder is created.
        let tree = folder_tree(&assets);
        let paths: Vec<&str> = tree.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths, vec!["", "textures"]);
        // The textures folder counts only the one top-level file.
        let textures = tree.iter().find(|n| n.path == "textures").unwrap();
        assert_eq!(textures.asset_count, 1);
        // The grid lists only the top-level asset.
        let listed: Vec<&str> = assets_in_folder(&assets, "textures", false)
            .iter()
            .map(|a| a.path.as_str())
            .collect();
        assert_eq!(listed, vec!["textures/sheet.png"]);
    }

    #[test]
    fn generated_dot_folders_are_hidden_from_user_facing_tree_and_listing() {
        let assets = vec![
            asset("scripts/Player.cs"),
            asset("scripts/.acacia-cache/obj/Release/net10.0/Player.dll"),
            asset("sprites/hero.png"),
        ];

        let tree = folder_tree(&assets);
        let folders: Vec<&str> = tree.iter().map(|node| node.path.as_str()).collect();
        assert_eq!(folders, vec!["", "scripts", "sprites"]);

        let scripts: Vec<&str> = assets_in_folder(&assets, "scripts", true)
            .iter()
            .map(|asset| asset.path.as_str())
            .collect();
        assert_eq!(scripts, vec!["scripts/Player.cs"]);
        assert!(!folder_exists(&assets, "scripts/.acacia-cache"));
    }

    #[test]
    fn folder_exists_matches_tree_membership() {
        let assets = vec![asset("textures/hero.png"), asset("textures/ui/ok.png")];
        assert!(folder_exists(&assets, ""), "root always exists");
        assert!(folder_exists(&assets, "textures"));
        assert!(folder_exists(&assets, "textures/ui"), "nested folder");
        assert!(folder_exists(&assets, "/assets/textures/"), "normalizes");
        assert!(!folder_exists(&assets, "audio"), "gone");
        // A folder that only "exists" via a subasset path does not count.
        let subasset_only = vec![asset("atlas.png"), asset("atlas.png#sprite/0")];
        assert!(!folder_exists(&subasset_only, "atlas.png"));
    }
}
