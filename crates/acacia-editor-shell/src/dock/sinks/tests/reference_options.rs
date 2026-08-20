use super::*;

#[test]
fn entity_row_resolves_name_and_carries_raw_value() {
    let nodes = vec![
        node("node-1", "Camera", None, 0),
        node("node-2", "Light", None, 1),
    ];
    let field = ref_field("node", "node-2");
    let row = inspector_row(&field, &options(&[], &nodes));

    assert_eq!(row.value.as_str(), "Light");
    assert_eq!(row.raw_value.as_str(), "node-2");
}

#[test]
fn entity_row_marks_dangling_reference() {
    let nodes = vec![node("node-1", "Camera", None, 0)];
    let field = ref_field("node", "ghost-id");
    let row = inspector_row(&field, &options(&[], &nodes));

    assert!(
        row.value.as_str().starts_with("missing:"),
        "dangling node id should surface as a missing marker, got {:?}",
        row.value.as_str()
    );
    assert_eq!(row.raw_value.as_str(), "ghost-id");
}

#[test]
fn reference_options_switch_source_list_on_kind() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        node("node-1", "Camera", None, 0),
        node("node-2", "Light", None, 1),
    ]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "acacia.image.texture",
        "art/hero.png",
    )]);
    let snapshot = state.snapshot();

    // "asset" with no expected kind and an empty filter -> the folder tree:
    // a folder branch row followed by its asset leaf (after the leading None).
    // Depth mirrors the asset-browser convention: the implicit root is 0, so a
    // top-level folder ("art") sits at depth 1 and its direct assets at depth 2.
    assert_eq!(
        ref_option_tree(&reference_options(
            &snapshot,
            "asset",
            "",
            "",
            &no_collapsed()
        )),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("art".to_string(), "art".to_string(), 1, true),
            ("Hero".to_string(), "asset-1".to_string(), 2, false),
        ]
    );
    // "node" -> the node tree (depth-annotated), after the leading None.
    assert_eq!(
        ref_option_tree(&reference_options(
            &snapshot,
            "node",
            "",
            "",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("Camera".to_string(), "node-1".to_string(), 0, false),
            ("Light".to_string(), "node-2".to_string(), 0, false),
        ]
    );
    // An unknown kind yields only the None row, so the picker can still clear.
    assert_eq!(
        ref_option_pairs(&reference_options(&snapshot, "", "", "", &HashSet::new())),
        vec![("None".to_string(), String::new())]
    );
}

#[test]
fn reference_options_filter_is_case_insensitive_substring_and_keeps_none() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        node("node-1", "Camera", None, 0),
        node("node-2", "Light", None, 1),
    ]);
    let snapshot = state.snapshot();

    // The None row is always present; the filter matches the label, ignoring
    // case, as a substring. A filtered node picker flattens to depth-0 leaves.
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "",
            "lig",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Light".to_string(), "node-2".to_string()),
        ]
    );
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "",
            "CAM",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Camera".to_string(), "node-1".to_string()),
        ]
    );
    // A filter that matches nothing still leaves the None row to clear with.
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "",
            "zzz",
            &HashSet::new()
        )),
        vec![("None".to_string(), String::new())]
    );
}

#[test]
fn reference_options_filter_nodes_by_native_or_script_component_type() {
    let mut camera = node("node-1", "Camera", None, 0);
    camera.components.insert(
        "Camera3D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut scripted = node("node-2", "Scripted", None, 1);
    scripted.scripts.insert(
        "Game.Target".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![camera, scripted, node("node-3", "Empty", None, 2)]);
    let descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("acacia.render3d.Camera3D").unwrap(),
        "Camera3D",
        "Camera 3D",
        acacia_api_desc::ComponentCategory::Rendering,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Requires3D,
    );
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();

    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "acacia.render3d.Camera3D",
            "",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Camera".to_string(), "node-1".to_string()),
        ]
    );
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "script://GameAssembly/Game.Target",
            "",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Scripted".to_string(), "node-2".to_string()),
        ]
    );
}

#[test]
fn reference_options_filter_assets_by_expected_kind() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("tex-1", "Hero", "acacia.image.texture", "art/hero.png"),
        AssetEntry::new("mat-1", "Brick", "Material", "art/brick.acaciadata"),
        AssetEntry::new("tex-2", "Sky", "acacia.image.texture", "art/sky.png"),
    ]);
    let snapshot = state.snapshot();

    // A "acacia.image.texture" field lists only the two textures, in name order; the
    // material is hidden.
    let texture = reference_options(
        &snapshot,
        "asset",
        "acacia.image.texture",
        "",
        &no_collapsed(),
    );
    let texture_leaves: Vec<String> = texture
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        texture_leaves,
        vec!["tex-1".to_string(), "tex-2".to_string()]
    );

    // No expected kind -> every asset (the material reappears), in name order.
    let any = reference_options(&snapshot, "asset", "", "", &no_collapsed());
    let any_leaves: Vec<String> = any
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        any_leaves,
        vec![
            "mat-1".to_string(),
            "tex-1".to_string(),
            "tex-2".to_string()
        ]
    );
}

#[test]
fn reference_options_kind_filter_stays_empty_when_nothing_matches() {
    // The descriptor names a kind no asset in the project carries. This must
    // stay empty after the None row so stale metadata does not silently pick
    // from the wrong asset type.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "mesh-1",
        "Cube",
        "acacia.mesh.mesh",
        "meshes/cube.mesh",
    )]);
    let snapshot = state.snapshot();

    let rows = reference_options(
        &snapshot,
        "asset",
        "acacia.tilemap.animationclip",
        "",
        &no_collapsed(),
    );
    let leaf_values: Vec<String> = rows
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert!(leaf_values.is_empty());
}

#[test]
fn reference_options_acacia_data_kind_matches_data_assets() {
    // `AssetRef<AcaciaData>` is the explicit base data-asset reference, so a
    // Data asset shows for an AcaciaData field.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "data-1",
            "Levels",
            "acacia.asset.data",
            "data/levels.acaciadata",
        ),
        AssetEntry::new("tex-1", "Hero", "acacia.image.texture", "art/hero.png"),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "asset", "AcaciaData", "", &no_collapsed());
    let leaf_values: Vec<String> = rows
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(leaf_values, vec!["data-1".to_string()]);
}

#[test]
fn reference_options_prune_empty_folders_and_honor_collapse() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "tex-1",
            "Hero",
            "acacia.image.texture",
            "art/sprites/hero.png",
        ),
        AssetEntry::new("mat-1", "Brick", "Material", "art/mats/brick.acaciadata"),
    ]);
    let snapshot = state.snapshot();

    // For a Texture field, only `art/sprites` holds a candidate; `art/mats`
    // (material-only) is pruned from the tree entirely.
    let full = reference_options(
        &snapshot,
        "asset",
        "acacia.image.texture",
        "",
        &no_collapsed(),
    );
    let folder_paths: Vec<String> = full
        .iter()
        .filter(|row| row.is_folder)
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        folder_paths,
        vec!["art".to_string(), "art/sprites".to_string()],
        "the material-only folder is pruned for a texture field"
    );

    // Collapsing `art/sprites` hides its asset leaf (and the leaf only — the
    // branch row itself stays so it can be re-expanded).
    let mut collapsed = HashSet::new();
    collapsed.insert("art/sprites".to_string());
    let collapsed_rows =
        reference_options(&snapshot, "asset", "acacia.image.texture", "", &collapsed);
    assert!(
        collapsed_rows
            .iter()
            .all(|row| row.value.as_str() != "tex-1"),
        "a collapsed folder must not list its assets"
    );
    assert!(
        collapsed_rows
            .iter()
            .any(|row| row.is_folder && row.value.as_str() == "art/sprites"),
        "the collapsed folder's own branch row stays visible"
    );
}

#[test]
fn reference_options_group_subassets_under_their_owning_file_branch() {
    // The BrowserQuest shape: a SpriteRenderer "Sprite" field whose only
    // candidates are sub-assets packed in `.png` sheets (path `<file>#<name>`).
    // The unsearched tree must not be empty: each sheet renders as a
    // collapsible file branch in its real folder, with its sprites as leaves.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "spr-1",
            "idle_0",
            "acacia.render2d.sprite",
            "sprites/clotharmor.png#sprite/idle_0",
        ),
        AssetEntry::new(
            "spr-2",
            "idle_down_0",
            "acacia.render2d.sprite",
            "sprites/agent.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "spr-3",
            "idle_right_0",
            "acacia.render2d.sprite",
            "sprites/agent.png#sprite/idle_right_0",
        ),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(
        &snapshot,
        "asset",
        "acacia.render2d.sprite",
        "",
        &no_collapsed(),
    );
    // The folder, two file branches (sorted by file name: agent before
    // clotharmor), and every sprite leaf — never just the lone None row.
    assert_eq!(
        ref_option_tree(&rows),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("sprites".to_string(), "sprites".to_string(), 1, true),
            (
                "agent.png".to_string(),
                "sprites/agent.png".to_string(),
                2,
                true
            ),
            ("idle_down_0".to_string(), "spr-2".to_string(), 3, false),
            ("idle_right_0".to_string(), "spr-3".to_string(), 3, false),
            (
                "clotharmor.png".to_string(),
                "sprites/clotharmor.png".to_string(),
                2,
                true,
            ),
            ("idle_0".to_string(), "spr-1".to_string(), 3, false),
        ],
        "sub-assets group under a collapsible file branch in their real folder"
    );
    // A chosen sub-asset leaf commits the same raw value (the asset id) the
    // flat search path commits, so picking from either source agrees.
    let searched = reference_options(
        &snapshot,
        "asset",
        "acacia.render2d.sprite",
        "idle_down",
        &no_collapsed(),
    );
    let searched_value = searched
        .iter()
        .find(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string());
    assert_eq!(searched_value, Some("spr-2".to_string()));
}

#[test]
fn reference_options_search_matches_subasset_owner_path() {
    // BrowserQuest character sprites display as frame names such as
    // `idle_down_0`; searching for the sheet/entity name must still find the
    // packed sprite sub-assets.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "spr-goblin",
            "idle_down_0",
            "acacia.render2d.sprite",
            "sprites/goblin.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "spr-agent",
            "idle_down_0",
            "acacia.render2d.sprite",
            "sprites/agent.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "clip-goblin",
            "goblin__idle_down.acaciadata",
            "acacia.animation2d.animationclip2d",
            "sprites/goblin__idle_down.acaciadata",
        ),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(
        &snapshot,
        "asset",
        "acacia.render2d.sprite",
        "goblin",
        &no_collapsed(),
    );
    assert_eq!(
        ref_option_tree(&rows),
        vec![
            ("None".to_string(), String::new(), 0, false),
            (
                "idle_down_0".to_string(),
                "spr-goblin".to_string(),
                0,
                false
            ),
        ]
    );
    let sprite = rows
        .iter()
        .find(|row| row.value.as_str() == "spr-goblin")
        .unwrap();
    assert_eq!(sprite.path.as_str(), "goblin.png");
}

#[test]
fn reference_options_collapse_file_branch_hides_only_its_subassets() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "spr-1",
            "idle_down_0",
            "acacia.render2d.sprite",
            "sprites/agent.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "spr-2",
            "idle_0",
            "acacia.render2d.sprite",
            "sprites/clotharmor.png#sprite/idle_0",
        ),
    ]);
    let snapshot = state.snapshot();

    // Collapsing one sheet hides its sprite leaves only; the branch row stays
    // (so it can be re-expanded) and the sibling sheet is untouched.
    let mut collapsed = HashSet::new();
    collapsed.insert("sprites/agent.png".to_string());
    let rows = reference_options(&snapshot, "asset", "acacia.render2d.sprite", "", &collapsed);
    assert!(
        rows.iter().all(|row| row.value.as_str() != "spr-1"),
        "a collapsed file branch must not list its sub-assets"
    );
    assert!(
        rows.iter()
            .any(|row| row.is_folder && row.value.as_str() == "sprites/agent.png" && !row.expanded),
        "the collapsed file branch's own row stays, marked not-expanded"
    );
    assert!(
        rows.iter().any(|row| row.value.as_str() == "spr-2"),
        "the sibling sheet's sub-assets remain visible"
    );

    // Collapsing the containing folder hides every file branch and leaf under
    // it, while the folder row itself stays.
    let mut folder_collapsed = HashSet::new();
    folder_collapsed.insert("sprites".to_string());
    let folder_rows = reference_options(
        &snapshot,
        "asset",
        "acacia.render2d.sprite",
        "",
        &folder_collapsed,
    );
    assert!(
        folder_rows
            .iter()
            .all(|row| !row.value.as_str().contains(".png")),
        "a collapsed folder hides its file branches"
    );
    assert!(
        folder_rows
            .iter()
            .any(|row| row.is_folder && row.value.as_str() == "sprites"),
        "the collapsed folder's own row stays"
    );
}

#[test]
fn reference_options_keep_folders_with_only_subasset_descendants() {
    // A folder reachable only through sub-assets (no top-level candidate of the
    // expected kind lives in it) must survive pruning, since its file branches
    // hold valid candidates.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        // A nested folder whose only Sprite candidates are sub-assets.
        AssetEntry::new(
            "spr-1",
            "tile_0",
            "acacia.render2d.sprite",
            "art/tiles/sheet.png#sprite/tile_0",
        ),
        // An unrelated material-only folder, which must still be pruned.
        AssetEntry::new("mat-1", "Brick", "Material", "art/mats/brick.acaciadata"),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(
        &snapshot,
        "asset",
        "acacia.render2d.sprite",
        "",
        &no_collapsed(),
    );
    let folder_paths: Vec<String> = rows
        .iter()
        .filter(|row| row.is_folder && !row.value.as_str().contains(".png"))
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        folder_paths,
        vec!["art".to_string(), "art/tiles".to_string()],
        "the sub-asset-only folder chain survives; the material-only folder is pruned"
    );
    assert!(
        rows.iter().any(|row| row.value.as_str() == "spr-1"),
        "the sub-asset under the kept folder is selectable"
    );
}

#[test]
fn reference_options_node_tree_is_depth_annotated() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        node("root", "Root", None, 0),
        node("child", "Child", Some("root"), 0),
        node("grandchild", "Grandchild", Some("child"), 0),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "node", "", "", &HashSet::new());
    assert_eq!(
        ref_option_tree(&rows),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("Root".to_string(), "root".to_string(), 0, false),
            ("Child".to_string(), "child".to_string(), 1, false),
            ("Grandchild".to_string(), "grandchild".to_string(), 2, false),
        ],
        "the node picker mirrors the world hierarchy's indentation"
    );
}
