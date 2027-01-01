#[test]
fn box_text_decoration_and_underline_offset_propagate_to_mounted_text_nodes() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; }",
        ".wrap { color: #ff0000; text-decoration: underline; text-underline-offset: 6px; }",
        ".inner { color: #0000ff; }",
        ".none { text-decoration: none; }",
        ".ib { display: inline-block; }",
        "</style>",
        "<div class=\"wrap\">",
        "  <span class=\"inner\" id=\"a\">hello</span>",
        "  <span class=\"none\" id=\"b\">world</span>",
        "  <span class=\"ib\" id=\"c\">box</span>",
        "</div>"
    );
    let (world, entity) = input_canvas(html, 400, 200);
    let spans = [
        ("a", node_index(&world, entity, "#a")),
        ("b", node_index(&world, entity, "#b")),
    ];
    let ib = node_index(&world, entity, "#c");
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let views = UIWorldViews::new(&world);
    let tree = views.tree(state);

    for (id, span) in spans {
        let text_node = tree.children(span)[0];
        let text_style = state.style(&world, text_node);
        assert!(
            text_style.text_decoration_line.underline,
            "{id} text should inherit underline"
        );
        assert_eq!(
            text_style.text_decoration_color,
            acacia_ui_style::ColorOrCurrent::Color(acacia_core::Color::RED),
            "{id} text should keep ancestor decoration color"
        );
        let shaped = state.shaped_text(&world, text_node).unwrap();
        let dec = shaped.lines[0].decorations[0];
        assert!(
            ((dec.underline_top - shaped.lines[0].y) - 6.0).abs() <= 0.01,
            "{id} underline offset should sit 6px below baseline"
        );
    }

    let ib_text = tree.children(ib)[0];
    assert!(!state.style(&world, ib_text).text_decoration_line.underline);
}

#[test]
fn inline_block_container_honors_text_indent_and_justify_and_rtl_start() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; }",
        "#j { width: 150px; font-size: 16px; line-height: 20px; text-indent: 24px; text-align: justify; }",
        "#r { width: 200px; font-size: 16px; line-height: 20px; direction: rtl; text-align: start; }",
        "</style>",
        "<div id=\"j\"><span>one</span> <span>two</span> <span>three</span> <span>four</span></div>",
        "<div id=\"r\"><span>abc</span></div>"
    );
    let (world, entity) = input_canvas(html, 400, 200);
    let j = node_index(&world, entity, "#j");
    let r = node_index(&world, entity, "#r");
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let views = UIWorldViews::new(&world);
    let tree = views.tree(state);

    let j_rect = state.layout_rect(&world, j).unwrap();
    let r_rect = state.layout_rect(&world, r).unwrap();
    let first_span = tree.children(j)[0];
    let first_text = tree.children(first_span)[0];
    let first_rect = state.layout_rect(&world, first_text).unwrap();
    let first_shape = tree.shaped_text(first_text).unwrap();
    let first_glyph_x = (first_rect.x() - j_rect.x()) + first_shape.lines[0].glyphs[0].layout_x;
    assert!(
        (first_glyph_x - 24.0).abs() <= 0.5,
        "line 0 should start at 24px text-indent, got {first_glyph_x}"
    );
    let first_line_y = first_rect.y() + first_shape.lines[0].top;
    let max_line0_right = tree
        .children(j)
        .iter()
        .filter_map(|&cid| tree.children(cid).first().copied())
        .filter_map(|tid| {
            let rect = state.layout_rect(&world, tid)?;
            let shape = tree.shaped_text(tid)?;
            Some((rect.x() - j_rect.x(), rect.y(), shape))
        })
        .flat_map(|(ox, oy, s)| {
            s.lines
                .iter()
                .filter(move |l| (oy + l.top - first_line_y).abs() < 1.0)
                .flat_map(move |l| l.glyphs.iter().map(move |g| ox + g.layout_x + g.advance_width))
        })
        .fold(0.0f32, f32::max);
    assert!(
        (max_line0_right - 150.0).abs() <= 0.5,
        "justified line 0 in inline formatting context should reach 150px, got {max_line0_right}"
    );

    let r_span = tree.children(r)[0];
    let r_text = tree.children(r_span)[0];
    let r_text_rect = state.layout_rect(&world, r_text).unwrap();
    let r_shape = tree.shaped_text(r_text).unwrap();
    let r_right = r_shape.lines[0]
        .glyphs
        .iter()
        .map(|g| (r_text_rect.x() - r_rect.x()) + g.layout_x + g.advance_width)
        .fold(0.0f32, f32::max);
    assert!(
        (r_right - 200.0).abs() <= 0.5,
        "rtl start alignment should align right edge to 200px, got {r_right}"
    );
}

#[test]
fn font_face_rule_loads_font_from_asset_server_and_resolves_alias() {
    let sheet = acacia_ui_style::parse_stylesheet(concat!(
        "@font-face { font-family: \"MountedFace\"; src: url(\"fonts/face.ttf\"); font-weight: 700; }",
        "html, body { margin: 0; font-family: \"MountedFace\", sans-serif; }",
    ))
    .unwrap();
    let mut server = AssetServer::new();
    server.register_loader(acacia_text::FontLoader);
    let face_id = acacia_core::AssetId::new();
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(face_id, "acacia.text.font", "fonts/face.ttf", Some("fonts/face.ttf"));
    server.add_catalog(catalog);
    let font_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../acacia-text/fonts/JetBrainsMono-Regular.ttf");
    let bytes = std::fs::read(font_path).expect("test font must exist");
    let handle = server.load_from_bytes::<acacia_text::Font>(face_id, &bytes);
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);

    let mut font_assets = UIFontAssets::new();
    font_assets.catalog_scanned = true;
    let mut world = World::new();
    world.insert_resource(server);
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(font_assets);
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());

    let entity = world.spawn();
    let mut state = crate::test_support::systems::build_test_state_on(&mut world, entity, &empty_doc(Vec::new()), None);
    state.stylesheets[0] = sheet;
    world.resource_mut::<UIDocumentStore>().insert(entity, state);

    crate::systems::text::ui_font_asset_sync_system(&mut world);
    let fs = world.resource::<acacia_text::FontSystem>();
    assert!(fs.resolve_family_name("MountedFace").is_some());
}
