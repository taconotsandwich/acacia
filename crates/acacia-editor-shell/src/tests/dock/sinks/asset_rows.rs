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
            "acacia.animation2d.animationclip2d",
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
fn parse_swatch_color_handles_rgba_rgb_and_invalid() {
    assert_eq!(
        parse_swatch_color("0.2, 0.4, 0.6, 1"),
        Color::from_argb_f32(1.0, 0.2, 0.4, 0.6)
    );
    assert_eq!(
        parse_swatch_color("0.2, 0.4, 0.6"),
        Color::from_argb_f32(1.0, 0.2, 0.4, 0.6)
    );
    let transparent = Color::from_argb_u8(0, 0, 0, 0);
    assert_eq!(parse_swatch_color(""), transparent);
    assert_eq!(parse_swatch_color("0.2, oops, 0.6"), transparent);
    assert_eq!(parse_swatch_color("0.1, 0.2"), transparent);
}

#[test]
fn css_swatch_color_handles_hex_and_named_values() {
    assert_eq!(
        css_swatch_color("#3c2a1f"),
        Color::from_argb_u8(255, 0x3c, 0x2a, 0x1f)
    );
    assert_eq!(
        css_swatch_color("#fff"),
        Color::from_argb_u8(255, 255, 255, 255)
    );
    assert_eq!(
        css_swatch_color("white"),
        Color::from_argb_u8(255, 255, 255, 255)
    );
    assert_eq!(
        css_swatch_color("transparent"),
        Color::from_argb_u8(0, 0, 0, 0)
    );
}

#[test]
fn color_row_derives_swatch_and_keeps_raw_value() {
    let field = ref_field("color", "0.2, 0.4, 0.6, 1");
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.value.as_str(), "0.2, 0.4, 0.6, 1");
    assert_eq!(row.swatch_color, Color::from_argb_f32(1.0, 0.2, 0.4, 0.6));
    // Non-reference rows never carry a raw reference value.
    assert_eq!(row.raw_value.as_str(), "");
}

#[test]
fn implied_alpha_color_matches_rgb_channel_formatting() {
    // A 3-component color leaves alpha implied opaque. All four channels must
    // read with one precision: the synthesized alpha adopts the sibling
    // channels' decimals rather than a bare canonical "1".
    let field = ref_field("color", "1.000, 1.000, 1.000");
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.editor_kind.as_str(), "rgba");
    assert_eq!(row.value_x.as_str(), "1.000");
    assert_eq!(row.value_y.as_str(), "1.000");
    assert_eq!(row.value_z.as_str(), "1.000");
    assert_eq!(row.value_w.as_str(), "1.000");
}

#[test]
fn asset_row_resolves_label_and_carries_raw_value() {
    let assets = vec![
        AssetEntry::new("asset-1", "Hero", "acacia.image.texture", "art/hero.png"),
        AssetEntry::new("asset-2", "Brick", "acacia.image.texture", "art/brick.png"),
    ];
    let field = ref_field("asset", "asset-2");
    let row = inspector_row(&field, &options(&assets, &[]));

    // The inline slot shows the human label; `raw_value` carries the UUID the
    // searchable picker highlights.
    assert_eq!(row.value.as_str(), "Brick");
    assert_eq!(row.raw_value.as_str(), "asset-2");
}

#[test]
fn asset_row_shows_none_for_unset_reference() {
    let assets = vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "acacia.image.texture",
        "art/hero.png",
    )];
    let field = ref_field("asset", "");
    let row = inspector_row(&field, &options(&assets, &[]));

    // An empty id is the unset state, not a dangling reference: it reads
    // "None" like the picker's clear entry instead of "missing:".
    assert_eq!(row.value.as_str(), "None");
    assert_eq!(row.raw_value.as_str(), "");
}

#[test]
fn asset_row_marks_dangling_reference() {
    let assets = vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "acacia.image.texture",
        "art/hero.png",
    )];
    let field = ref_field("asset", "ghost-id");
    let row = inspector_row(&field, &options(&assets, &[]));

    assert!(
        row.value.as_str().starts_with("missing:"),
        "dangling asset id should surface as a missing marker, got {:?}",
        row.value.as_str()
    );
    // The raw (unresolved) id is still carried so the picker reflects the
    // dangling selection rather than silently showing "None".
    assert_eq!(row.raw_value.as_str(), "ghost-id");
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
    assert_eq!(
        asset_kind_icon("acacia.animation2d.animationclip2d"),
        "film"
    );
    assert_eq!(
        asset_kind_icon("acacia.animation3d.animationclip3d"),
        "film"
    );
    assert_eq!(asset_kind_icon("Timeline"), "film");
    assert_eq!(asset_kind_icon("acacia.video.videoclip"), "video-camera");
    assert_eq!(asset_kind_icon("Material"), "swatch");
    assert_eq!(asset_kind_icon("acacia.node.nodeasset"), "globe-alt");
    assert_eq!(asset_kind_icon("acacia.asset.script"), "document-text");
    assert_eq!(asset_kind_icon("acacia.tilemap.tileset"), "map");
    assert_eq!(asset_kind_icon("acacia.tilemap.tiledata"), "map");
    assert_eq!(
        asset_kind_icon("acacia.uicore.compileduidocument"),
        "rectangle-group"
    );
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
fn asset_row_carries_kind_icon_and_thumbnail_flag() {
    let thumbs = ThumbnailCache::default();
    // A non-image asset: no real preview, so the row shows its kind glyph.
    let data = AssetEntry::new(
        "d1",
        "Goblin",
        "acacia.asset.data",
        "data/goblin.acaciadata",
    );
    let data_row = asset_row(&data, "", &thumbs, "/unused");
    assert_eq!(data_row.icon.as_str(), "circle-stack");
    assert!(!data_row.has_thumbnail);

    // An image asset: a decoded preview exists, so the row keeps the thumbnail
    // and the per-kind glyph is suppressed by `has_thumbnail`.
    let texture = AssetEntry::new("t1", "Hero", "acacia.image.texture", "art/hero.png");
    let texture_row = asset_row(&texture, "", &thumbs, "/unused");
    assert_eq!(texture_row.icon.as_str(), "photo");
    assert!(texture_row.has_thumbnail);

    // A video clip: a decoded poster frame exists, so the tile must show it
    // rather than fall back to the kind glyph. (Regression guard: the flag
    // must track `is_video_asset`, not just `is_image_path`.)
    let clip = AssetEntry::new("v1", "Intro", "acacia.video.videoclip", "videos/intro.avi");
    let clip_row = asset_row(&clip, "", &thumbs, "/unused");
    assert!(
        clip_row.has_thumbnail,
        "a VideoClip row must advertise its poster thumbnail"
    );
}

#[test]
fn asset_icon_lets_a_concrete_kind_win_over_the_data_bucket() {
    // A game data asset registers under its concrete type name, which the kind
    // table cannot enumerate (so `asset_kind_icon` falls back to "document") —
    // there the harvested data type promotes the row to the data bucket.
    let typed = AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata")
        .with_data_type_name("WeaponStatsData");
    assert_eq!(asset_icon(&typed), "circle-stack");

    // But a kind with a glyph of its own must NOT be swallowed by the data
    // bucket even though it also carries a harvested data type equal to its
    // kind: animation clips and timelines still read as `film`, video clips as
    // `video-camera` (kind precedence, finding: the data-bucket short-circuit
    // hid these behind the generic database glyph).
    let clip2d = AssetEntry::new(
        "a2",
        "idle",
        "acacia.animation2d.animationclip2d",
        "sprites/idle.acaciadata",
    )
    .with_data_type_name("acacia.animation2d.animationclip2d");
    assert_eq!(asset_icon(&clip2d), "film");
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
        "Timeline",
        "timelines/cutscene.acaciadata",
    )
    .with_data_type_name("Timeline");
    assert_eq!(asset_icon(&timeline), "film");
    let video = AssetEntry::new("v1", "intro", "acacia.video.videoclip", "videos/intro.avi")
        .with_data_type_name("acacia.video.videoclip");
    assert_eq!(asset_icon(&video), "video-camera");

    // A generic data asset (registry kind "acacia.asset.data") still reads as the data
    // bucket, and a plain untyped kind keeps its own glyph.
    let generic = AssetEntry::new(
        "d2",
        "Goblin",
        "acacia.asset.data",
        "data/goblin.acaciadata",
    );
    assert_eq!(asset_icon(&generic), "circle-stack");
    let untyped = AssetEntry::new("t1", "Hero", "acacia.image.texture", "art/hero.png");
    assert_eq!(asset_icon(&untyped), "photo");
}

#[test]
fn asset_data_type_label_collapses_self_typed_kind() {
    let self_typed = AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata")
        .with_data_type_name("WeaponStatsData");
    assert_eq!(asset_data_type_label(&self_typed), "WeaponStatsData (Data)");

    let plain_kind = AssetEntry::new("d2", "axe", "acacia.asset.data", "data/axe.acaciadata")
        .with_data_type_name("WeaponStatsData");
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
    assert_eq!(
        filtered_ids(&assets, "acacia.node.nodeasset"),
        vec!["imported"]
    );
}

#[test]
fn concrete_data_type_ref_matches_its_own_type_name() {
    // `AssetRef<WeaponStatsData>` matches a data asset registered under that
    // concrete type name, but not an unrelated data type.
    let assets = vec![
        AssetEntry::new("weapon", "Axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData"),
        AssetEntry::new("dialog", "Intro", "DialogData", "data/intro.acaciadata")
            .with_data_type_name("DialogData"),
    ];
    assert_eq!(filtered_ids(&assets, "WeaponStatsData"), vec!["weapon"]);
}

#[test]
fn acacia_data_ref_matches_all_data_assets() {
    // `AssetRef<AcaciaData>` is the base data reference: it accepts BOTH a
    // path-inferred "acacia.asset.data" asset and a concrete typed one (data_type_name set),
    // but not a non-data asset.
    let assets = vec![
        AssetEntry::new(
            "plain",
            "Levels",
            "acacia.asset.data",
            "data/levels.acaciadata",
        ),
        AssetEntry::new("typed", "Axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData"),
        AssetEntry::new("tex", "Hero", "acacia.image.texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "AcaciaData"), vec!["plain", "typed"]);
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
        AssetEntry::new(
            "data",
            "Stats",
            "acacia.asset.data",
            "data/stats.acaciadata",
        ),
        AssetEntry::new("tex", "Hero", "acacia.image.texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "Material"), vec!["unlit", "pbr"]);
}
