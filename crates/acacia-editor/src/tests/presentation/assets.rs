use super::*;

fn names(assets: &[&AssetEntry]) -> Vec<String> {
    let mut names = assets.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn filtered_assets_empty_filter_is_folder_scoped_recursive() {
    let assets = vec![
        AssetEntry::new("a", "Hero", "acacia.image.texture", "art/hero.png"),
        AssetEntry::new("b", "Brick", "acacia.image.texture", "art/brick.png"),
        // Lives in a subfolder of "art"; the content pane lists the whole
        // subtree, so it appears with an empty filter too.
        AssetEntry::new("c", "Button", "acacia.image.texture", "art/ui/button.png"),
    ];

    // Empty and whitespace-only filters both list the folder's whole subtree.
    for filter in ["", "   "] {
        let rows = filtered_assets_in_folder(&assets, "art", filter);
        assert_eq!(names(&rows), vec!["Brick", "Button", "Hero"]);
    }
}

#[test]
fn browser_scope_lists_the_whole_subtree_while_tiles_stay_direct() {
    let assets = vec![
        AssetEntry::new("a", "Hero", "acacia.image.texture", "art/hero.png"),
        // Nested two folders below the root scope.
        AssetEntry::new("b", "Button", "acacia.image.texture", "art/ui/button.png"),
    ];

    // The content pane at the root lists every asset in the project, including
    // the one nested two levels deep.
    let rows = filtered_assets_in_folder(&assets, "", "");
    assert_eq!(names(&rows), vec!["Button", "Hero"]);

    // Folder tiles stay direct children: the root offers only "art" to navigate
    // into, never the deeper "art/ui".
    let tiles = child_folder_nodes(&assets, "")
        .into_iter()
        .map(|node| node.path)
        .collect::<Vec<_>>();
    assert_eq!(tiles, vec!["art".to_string()]);
}

#[test]
fn filtered_assets_non_empty_filter_is_folder_subtree_path_or_name_search() {
    let assets = vec![
        AssetEntry::new("a", "Hero", "acacia.image.texture", "art/hero.png"),
        AssetEntry::new("b", "Brick", "acacia.image.texture", "art/brick.png"),
        AssetEntry::new("c", "Button", "acacia.image.texture", "art/ui/button.png"),
        AssetEntry::new("d", "Brush", "acacia.image.texture", "tools/brush.png"),
        AssetEntry::new(
            "e",
            "Idle",
            "acacia.animation2d.spriteanimationclip",
            "sprites/sword1__idle_down.acaciadata",
        ),
        AssetEntry::new(
            "f",
            "Cache",
            "acacia.loader.text",
            "scripts/.acacia-cache/obj/cache.txt",
        ),
    ];

    // Non-empty search is scoped to the selected folder, but recurses through
    // its descendants so nested assets remain reachable from a parent folder.
    let rows = filtered_assets_in_folder(&assets, "art", "B");
    assert_eq!(names(&rows), vec!["Brick", "Button"]);

    // Different casing and path-only matches work inside the selected subtree.
    let rows = filtered_assets_in_folder(&assets, "sprites", "SWORD1");
    assert_eq!(names(&rows), vec!["Idle"]);

    // Searches outside the selected folder no longer bleed into the grid.
    let rows = filtered_assets_in_folder(&assets, "art", "SWORD1");
    assert!(rows.is_empty());

    // Generated cache files remain hidden from search.
    assert!(filtered_assets_in_folder(&assets, "", "cache").is_empty());

    // No match yields an empty grid.
    assert!(filtered_assets_in_folder(&assets, "art", "zzz").is_empty());
}

#[test]
fn asset_kind_icon_maps_known_kinds_to_heroicon_tokens() {
    // Registry type names and path-inferred kinds both resolve to a glyph.
    assert_eq!(asset_kind_icon("acacia.asset.data"), "circle-stack");
    assert_eq!(asset_kind_icon("acaciadata"), "circle-stack");
    assert_eq!(asset_kind_icon("acacia.image.texture"), "photo");
    assert_eq!(asset_kind_icon("acacia.render2d.sprite"), "photo");
    assert_eq!(asset_kind_icon("Image"), "photo");
    assert_eq!(asset_kind_icon("acacia.render2d.textureatlas"), "photo");
    assert_eq!(asset_kind_icon("acacia.mesh.mesh"), "cube");
    assert_eq!(asset_kind_icon("acacia.asset.model"), "cube");
    assert_eq!(asset_kind_icon("acacia.audio.audioclip"), "musical-note");
    assert_eq!(asset_kind_icon("Audio"), "musical-note");
    assert_eq!(asset_kind_icon("acacia.animation2d.spriteanimationclip"), "film");
    assert_eq!(asset_kind_icon("acacia.animation3d.animationclip3d"), "film");
    assert_eq!(asset_kind_icon("acacia.timeline.timeline"), "film");
    assert_eq!(asset_kind_icon("acacia.video.videoclip"), "video-camera");
    assert_eq!(asset_kind_icon("Material"), "swatch");
    assert_eq!(asset_kind_icon("acacia.node.nodeasset"), "globe-alt");
    assert_eq!(asset_kind_icon("acacia.asset.script"), "document-text");
    assert_eq!(asset_kind_icon("acacia.tilemap.tileset"), "map");
    assert_eq!(asset_kind_icon("acacia.tilemap.tiledata"), "map");
}

#[test]
fn asset_kind_icon_falls_back_to_document_for_unmatched_kinds() {
    // Text/binary assets, project/solution files, sub-asset kinds, and anything
    // without a fitting Heroicon all share the generic document glyph rather
    // than stretching a metaphor.
    for kind in [
        "acacia.loader.text",
        "acacia.loader.bytes",
        "Script Project",
        "Solution",
        "acacia.animation3d.animationgraph",
        "acacia.animation3d.morphtargetdata",
        "Node File",
        "Totally Unknown",
        "",
    ] {
        assert_eq!(
            asset_kind_icon(kind),
            "document",
            "unmatched kind {kind:?} should fall back to document"
        );
    }
}

#[test]
fn asset_icon_lets_a_concrete_kind_win_over_the_data_bucket() {
    // A game data asset registers under its concrete type name, which the kind
    // table cannot enumerate (so `asset_kind_icon` falls back to "document") —
    // there the harvested data type promotes the row to the data bucket.
    let typed =
        AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata").with_data_type_name("WeaponStatsData");
    assert_eq!(asset_icon(&typed), "circle-stack");

    // But a kind with a glyph of its own must NOT be swallowed by the data
    // bucket even though it also carries a harvested data type equal to its
    // kind: animation clips and timelines still read as `film`, video clips as
    // `video-camera` (kind precedence, finding: the data-bucket short-circuit
    // hid these behind the generic database glyph).
    let sprite_clip = AssetEntry::new(
        "a2",
        "idle",
        "acacia.animation2d.spriteanimationclip",
        "sprites/idle.acaciadata",
    )
    .with_data_type_name("acacia.animation2d.spriteanimationclip");
    assert_eq!(asset_icon(&sprite_clip), "film");
    let clip3d = AssetEntry::new(
        "a3",
        "walk",
        "acacia.animation3d.animationclip3d",
        "anim/walk.acaciadata",
    )
    .with_data_type_name("acacia.animation3d.animationclip3d");
    assert_eq!(asset_icon(&clip3d), "film");
    let timeline = AssetEntry::new(
        "tl",
        "cutscene",
        "acacia.timeline.timeline",
        "timelines/cutscene.acaciadata",
    )
    .with_data_type_name("acacia.timeline.timeline");
    assert_eq!(asset_icon(&timeline), "film");
    let video = AssetEntry::new("v1", "intro", "acacia.video.videoclip", "videos/intro.avi")
        .with_data_type_name("acacia.video.videoclip");
    assert_eq!(asset_icon(&video), "video-camera");

    // A generic data asset (registry kind "acacia.asset.data") still reads as the data
    // bucket, and a plain untyped kind keeps its own glyph.
    let generic = AssetEntry::new("d2", "Goblin", "acacia.asset.data", "data/goblin.acaciadata");
    assert_eq!(asset_icon(&generic), "circle-stack");
    let untyped = AssetEntry::new("t1", "Hero", "acacia.image.texture", "art/hero.png");
    assert_eq!(asset_icon(&untyped), "photo");
    let ui_doc = AssetEntry::new("u1", "Hud", "acacia.node.nodeasset", "ui/hud.html");
    assert_eq!(asset_icon(&ui_doc), "rectangle-group");
}

#[test]
fn asset_data_type_label_collapses_self_typed_kind() {
    let self_typed =
        AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata").with_data_type_name("WeaponStatsData");
    assert_eq!(asset_data_type_label(&self_typed), "WeaponStatsData (Data)");
    let texture = AssetEntry::new("r1", "minimap", "acacia.render.rendertexture", "art/minimap.acaciadata")
        .with_data_type_name("acacia.render.rendertexture");
    assert_eq!(asset_data_type_label(&texture), "Render Texture (Data)");

    let plain_kind =
        AssetEntry::new("d2", "axe", "acacia.asset.data", "data/axe.acaciadata").with_data_type_name("WeaponStatsData");
    assert_eq!(
        asset_data_type_label(&plain_kind),
        "WeaponStatsData (acacia.asset.data)"
    );

    let non_data = AssetEntry::new("t1", "Hero", "acacia.image.texture", "art/hero.png");
    assert_eq!(asset_data_type_label(&non_data), "");
}

/// Collect the ids of the assets a kind filter keeps, for terse assertions.
fn filtered_ids(assets: &[AssetEntry], asset_kind: &str) -> Vec<String> {
    filter_assets_by_kind(assets, asset_kind)
        .into_iter()
        .map(|asset| asset.id.clone())
        .collect()
}

#[test]
fn texture_asset_ref_matches_texture_kind() {
    // `AssetRef<TextureAsset>` metadata is emitted with catalog key "acacia.image.texture".
    let assets = vec![
        AssetEntry::new("tex", "Hero", "acacia.image.texture", "art/hero.png"),
        AssetEntry::new("mesh", "Crate", "acacia.mesh.mesh", "art/crate.obj"),
    ];
    assert_eq!(filtered_ids(&assets, "acacia.image.texture"), vec!["tex"]);
}

#[test]
fn node_asset_ref_matches_canonical_node_kind() {
    // `AssetRef<NodeAsset>` metadata is emitted with catalog key "acacia.node.nodeasset".
    let assets = vec![
        AssetEntry::new("old", "Level", "Node File", "worlds/level.acacia"),
        AssetEntry::new(
            "imported",
            "NodeAsset",
            "acacia.node.nodeasset",
            "worlds/node_asset.acacia",
        ),
        AssetEntry::new("tex", "Hero", "acacia.image.texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "acacia.node.nodeasset"), vec!["imported"]);
}

#[test]
fn concrete_data_type_ref_matches_its_own_type_name() {
    // `AssetRef<WeaponStatsData>` matches a data asset registered under that
    // concrete type name, but not an unrelated data type.
    let assets = vec![
        AssetEntry::new("weapon", "Axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData"),
        AssetEntry::new("dialog", "Intro", "DialogData", "data/intro.acaciadata").with_data_type_name("DialogData"),
    ];
    assert_eq!(filtered_ids(&assets, "WeaponStatsData"), vec!["weapon"]);
}

#[test]
fn acacia_data_ref_matches_all_data_assets() {
    // `AssetRef<AcaciaDataAsset>` is the base data reference: it accepts BOTH a
    // path-inferred "acacia.asset.data" asset and a concrete typed one (data_type_name set),
    // but not a non-data asset.
    let assets = vec![
        AssetEntry::new("plain", "Levels", "acacia.asset.data", "data/levels.acaciadata"),
        AssetEntry::new("typed", "Axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData"),
        AssetEntry::new("tex", "Hero", "acacia.image.texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "acacia.asset.data"), vec!["plain", "typed"]);
}

#[test]
fn material_asset_ref_matches_material_variants() {
    // `AssetRef<MaterialAsset>` is the base material reference: it accepts
    // authored material variants, but not unrelated data or texture assets.
    let assets = vec![
        AssetEntry::new(
            "unlit",
            "Flat",
            "acacia.material.unlitmaterial",
            "materials/flat.acaciadata",
        ),
        AssetEntry::new(
            "pbr",
            "Rock",
            "acacia.material.pbrmaterial",
            "materials/rock.acaciadata",
        ),
        AssetEntry::new("data", "Stats", "acacia.asset.data", "data/stats.acaciadata"),
        AssetEntry::new("tex", "Hero", "acacia.image.texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "Material"), vec!["unlit", "pbr"]);
}

#[test]
fn folder_row_labels_root_as_assets_and_marks_selection() {
    let root = FolderNode {
        path: String::new(),
        name: String::new(),
        depth: 0,
        asset_count: 3,
        has_children: true,
    };
    // The root's display name is substituted for the empty segment, and it is
    // selected when the browser is scoped to "".
    let row = folder_row(&root, "");
    assert_eq!(row.path.as_str(), "");
    assert_eq!(row.name.as_str(), "Assets");
    assert_eq!(row.asset_count, 3);
    assert!(row.selected);

    let child = FolderNode {
        path: "textures/ui".to_string(),
        name: "ui".to_string(),
        depth: 2,
        asset_count: 2,
        has_children: false,
    };
    // A nested folder keeps its own name and is selected only when it is the
    // scoped folder.
    let row = folder_row(&child, "textures/ui");
    assert_eq!(row.path.as_str(), "textures/ui");
    assert_eq!(row.name.as_str(), "ui");
    assert_eq!(row.depth, 2);
    assert!(row.selected);
    assert!(!folder_row(&child, "textures").selected);
}

#[test]
fn selected_asset_fields_derives_strip_strings_including_joined_labels() {
    let mut state = crate::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("asset-1", "Hero", "acacia.image.texture", "art/hero.png")
            .with_labels(vec!["enemy".to_string(), "boss".to_string()]),
        AssetEntry::new("asset-2", "Brick", "acacia.image.texture", "art/brick.png"),
    ]);
    state.select_asset("asset-1");
    let snapshot = state.snapshot();

    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "Hero");
    assert_eq!(fields.kind, "acacia.image.texture");
    assert_eq!(fields.path, "art/hero.png");
    // `with_labels` normalizes (sorts/dedupes); the strip joins with ", ".
    assert_eq!(fields.labels, "boss, enemy");
}

#[test]
fn selected_asset_fields_are_empty_for_no_labels_and_no_selection() {
    let mut state = crate::state::EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "Brick",
        "acacia.image.texture",
        "art/brick.png",
    )]);

    // A selected asset with no labels yields an empty labels string.
    state.select_asset("asset-1");
    let snapshot = state.snapshot();
    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "Brick");
    assert_eq!(fields.labels, "");

    // No selection yields all-empty fields.
    state.clear_selection();
    let snapshot = state.snapshot();
    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "");
    assert_eq!(fields.kind, "");
    assert_eq!(fields.path, "");
    assert_eq!(fields.state, "");
    assert_eq!(fields.labels, "");
}

#[test]
fn browser_density_has_one_authoritative_zoom_and_mode() {
    let mut view = crate::presentation::AssetBrowserView::default();
    view.filter = "texture".into();
    view.set_list(true);
    assert_eq!(view.zoom(), 0.7);
    assert!(view.is_list());
    view.set_zoom(1.5);
    assert!(!view.is_list());
    assert_eq!(view.zoom(), 1.5);
    view.set_zoom(-1.0);
    assert!(view.is_list());
    view.set_zoom(f32::NAN);
    assert_eq!(view.zoom(), 0.7);
    view.set_zoom(3.0);
    assert_eq!(view.zoom(), 2.0);
    view.set_list(false);
    assert_eq!(view.zoom(), 1.0);
    assert_eq!(view.filter, "texture");
}

#[test]
fn parse_labels_trims_and_drops_empties() {
    assert_eq!(
        parse_labels(" hero ,  enemy,prop "),
        vec!["hero".to_string(), "enemy".to_string(), "prop".to_string()]
    );
    // Trailing/leading commas and whitespace-only entries never yield a blank
    // label; an all-empty input collapses to no labels (clears them).
    assert_eq!(parse_labels("a,,b, ,"), vec!["a".to_string(), "b".to_string()]);
    assert!(parse_labels("").is_empty());
    assert!(parse_labels("   ,  , ").is_empty());
}
