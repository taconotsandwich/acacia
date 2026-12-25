use super::*;

fn asset(path: &str) -> AssetEntry {
    AssetEntry::new(format!("id:{path}"), super_name(path), "acacia.image.texture", path)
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
    assert_eq!(immediate_child_folder("", "textures/ui"), Some("textures".to_string()));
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
fn an_asset_keeps_its_file_name_in_another_folder() {
    assert_eq!(
        asset_path_in_folder("assets/notes/todo.txt", "archive/old"),
        "assets/archive/old/todo.txt"
    );
    assert_eq!(
        asset_path_in_folder("assets/notes/todo.txt", "/assets/archive/"),
        "assets/archive/todo.txt"
    );
    assert_eq!(asset_path_in_folder("assets/notes/todo.txt", ""), "assets/todo.txt");
    assert_eq!(asset_path_in_folder("todo.txt", "notes"), "assets/notes/todo.txt");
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
        .map(|node| (node.path.as_str(), node.depth, node.asset_count, node.has_children))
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
    assert_eq!(assets_in_folder(&assets, "/assets/textures/", false).len(), 1);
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
        asset("scripts/.vs/ProjectEvaluation/player.projects.v9.cache"),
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
    assert!(!folder_exists(&assets, "scripts/.vs"));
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
