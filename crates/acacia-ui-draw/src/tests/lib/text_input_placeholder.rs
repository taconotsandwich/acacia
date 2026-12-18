

#[test]
pub(crate) fn empty_input_paints_its_placeholder_without_entering_the_document() {
    crate::test_support::empty_input_paints_its_placeholder_without_entering_the_document();
}

#[test]
fn a_placeholder_derives_the_authored_text_exactly() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#text-dogfood { width: 240px; height: 28px; }
</style></head><body><input id="text-dogfood" type="text" placeholder="姓名 / NAME / 🎸"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#text-dogfood");
    placeholder_frame(&mut world);

    assert_eq!(
        derived_text(&world, entity, input).as_deref(),
        Some("姓名 / NAME / 🎸"),
        "the authored hint is displayed verbatim, spaces and all"
    );
    assert_eq!(canvas(&world, entity).direct_text_content(input), None);
}

#[test]
fn a_late_font_load_reshapes_the_placeholder_instead_of_losing_it() {
    const FONT_BYTES: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf"
    ));

    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);
    assert!(!node_glyphs(&world, entity, input).is_empty());

    // A game font finishes loading. Every shaped result is dropped, including
    // the measure cache -- it is keyed by the requested font style, not by the
    // faces that were registered when the shape was produced.
    let font_id = acacia_core::AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_ui_text::FontLoader);
    let handle = server.load_from_bytes::<acacia_ui_text::Font>(font_id, FONT_BYTES);
    let mut fonts = UIFontAssets::new();
    fonts.catalog_scanned = true;
    fonts.handles.insert(font_id, handle);
    world.insert_resource(server);
    world.insert_resource(fonts);
    ui_font_asset_sync_system(&mut world);

    {
        let state = canvas(&world, entity);
        assert!(
            state.measure_cache.is_empty(),
            "shapes produced before the font arrived must not be replayed"
        );
        assert!(!state.shaped_text.contains_key(&input));
        assert!(
            state
                .view()
                .live_node(input)
                .unwrap()
                .state()
                .dirty
                .contains(DirtyFlags::LAYOUT_DIRTY),
            "a field whose display text is derived has to be re-shaped after a font load"
        );
    }

    // The font system is not installed on the frame that lays out next; the
    // field stays queued for re-shaping rather than settling with no hint.
    let font_system = world
        .remove_resource::<FontSystem>()
        .expect("font system resource");
    placeholder_frame(&mut world);
    {
        let state = canvas(&world, entity);
        assert!(!state.shaped_text.contains_key(&input));
        assert!(
            state
                .view()
                .live_node(input)
                .unwrap()
                .state()
                .dirty
                .contains(DirtyFlags::LAYOUT_DIRTY),
            "a font-less pass leaves the field to be re-shaped later"
        );
    }
    assert!(node_glyphs(&world, entity, input).is_empty());

    world.insert_resource(font_system);
    placeholder_frame(&mut world);

    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));
    let glyphs = node_glyphs(&world, entity, input);
    assert!(
        !glyphs.is_empty(),
        "the hint returns once the font resolves after the first frame"
    );
    assert!(glyphs.iter().all(is_muted));
}

#[test]
fn settled_unsuccessful_fonts_invalidate_the_pending_placeholder_shape() {
    use acacia_core::AssetState;
    use acacia_loader::{AssetError, Handle };
    use acacia_ui_text::Font;
    for terminal in [
        AssetState::Loaded,
        AssetState::Failed,
        AssetState::Missing,
    ] {
        let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
        let input = node_index(&world, entity, "#f");
        let handle = Handle::<Font>::new(acacia_core::AssetId::new());
        let mut fonts = UIFontAssets::new();
        fonts.catalog_scanned = true;
        fonts.handles.insert(handle.id(), handle.clone());
        world.insert_resource(AssetServer::new());
        world.insert_resource(fonts);
        ui_font_asset_sync_system(&mut world);
        assert!(handle.set_loading());
        ui_font_asset_sync_system(&mut world);
        placeholder_frame(&mut world);
        assert!(canvas(&world, entity).shaped_text.contains_key(&input));
        let faces = world.get_resource::<FontSystem>().unwrap().face_count();

        let settled = match terminal {
            AssetState::Loaded => handle.set_loaded(Font {
                bytes: Vec::new(),
                family: String::new(),
                weight: 400,
                style: acacia_ui_style::FontStyle::Normal,
                stretch: Default::default(),
            }),
            AssetState::Failed => handle.set_failed(std::sync::Arc::new(AssetError::Deserialize(
                "invalid font".into(),
            ))),
            AssetState::Missing => handle.set_missing(),
            _ => unreachable!(),
        };
        assert!(settled);
        ui_font_asset_sync_system(&mut world);
        assert_eq!(
            world.get_resource::<FontSystem>().unwrap().face_count(),
            faces
        );
        assert!(
            !canvas(&world, entity).shaped_text.contains_key(&input),
            "terminal font loads must retry diagnostics even without a new face"
        );
        assert!(canvas(&world, entity).measure_cache.is_empty());
        placeholder_frame(&mut world);
        assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));
        assert!(!node_glyphs(&world, entity, input).is_empty());
    }
}

#[test]
fn authored_placeholder_pseudo_element_paints_the_hint_as_authored() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f::placeholder { color: #00ff00; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text" placeholder="NAME"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);

    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "the field paints its hint");
    assert!(
        glyphs
            .iter()
            .all(|glyph| glyph.color == [0.0, 1.0, 0.0, 1.0]),
        "the authored ::placeholder colour replaces the muted text colour: {:?}",
        glyphs.first().map(|glyph| glyph.color)
    );
}
