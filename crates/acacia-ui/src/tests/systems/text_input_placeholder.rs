// A text input's placeholder is derived per frame from state the field already
// has -- its committed text children and its uncommitted IME composition -- and
// painted through the ordinary text path with a muted colour. These tests pin
// the states that derivation has to get right, and at every one of them that
// the hint never becomes document text, the control value, or a caret position.

const PLACEHOLDER_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text" placeholder="NAME"></input></body></html>"#;

const BARE_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

/// Alpha a derived placeholder paints with in these fixtures: the field's own
/// opaque colour muted by the placeholder alpha multiplier.
const MUTED_ALPHA: f32 = 0.5;

/// One frame of the engine's UI schedule, in its authored order: styles
/// resolve, layout shapes text (including a control's derived display text),
/// the atlas gains the glyphs, and paint emits them.
fn placeholder_frame(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

/// Glyphs painted for `node` itself. A text input's display text is derived and
/// shaped under the control's own index, so for an `<input>` this is exactly
/// what the field showed: its preedit, its value, or its hint.
fn node_glyphs(world: &World, entity: acacia_core::Entity, node: u32) -> Vec<UiTextInstance> {
    canvas(world, entity)
        .geometry_cache
        .get(node)
        .map(|geo| geo.text.clone())
        .unwrap_or_default()
}

fn caret_x(world: &World, entity: acacia_core::Entity, node: u32) -> f32 {
    let state = canvas(world, entity);
    let rects = &state
        .geometry_cache
        .get(node)
        .expect("painted control")
        .control_rects;
    assert_eq!(
        rects.len(),
        1,
        "a focused text input paints exactly one caret"
    );
    rects[0].position[0]
}

fn is_muted(glyph: &UiTextInstance) -> bool {
    (glyph.color[3] - MUTED_ALPHA).abs() < 1e-4
}

/// Glyphs in the frame's draw list that were painted with the muted placeholder
/// colour, anywhere on the canvas.
fn painted_muted_glyphs(world: &World) -> usize {
    world
        .resource::<UiDrawList>()
        .text_instances
        .iter()
        .filter(|glyph| is_muted(glyph))
        .count()
}

fn derived_text(world: &World, entity: acacia_core::Entity, node: u32) -> Option<String> {
    canvas(world, entity)
        .shaped_text_keys
        .get(&node)
        .map(|key| key.text.clone())
}

#[test]
fn empty_input_paints_its_placeholder_without_entering_the_document() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(
            state.direct_text_content(input),
            None,
            "the hint must not become the document's text"
        );
        assert_eq!(
            state.dom().nodes[input as usize].attribute("value"),
            None,
            "the hint must not become the control's value"
        );
        assert_eq!(state.selection().caret(), 0);
    }
    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));

    let glyphs = node_glyphs(&world, entity, input);
    assert!(
        !glyphs.is_empty(),
        "an empty, unfocused field paints its placeholder"
    );
    assert!(glyphs.iter().all(is_muted), "the hint paints muted");
    assert!(
        !world.resource::<UiDrawList>().text_instances.is_empty(),
        "the hint reaches the draw list, not just the geometry cache"
    );
}

#[test]
fn a_placeholder_derives_the_authored_text_exactly() {
    let doc = r#"<html><head><style>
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
fn focusing_an_empty_field_keeps_the_hint_and_leaves_the_caret_alone() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(state.focused_node, Some(input));
        assert_eq!(state.selection().caret(), 0);
        assert_eq!(state.direct_text_content(input), None);
    }
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "focus must not clear the hint");
    assert!(glyphs.iter().all(is_muted));
    let hinted_caret = caret_x(&world, entity, input);

    // The same field with no placeholder authored: an identical caret position
    // proves the hint never reached the text the caret is measured against.
    let (mut bare_world, bare_entity) = input_canvas(BARE_DOC, 300, 100);
    let bare_input = node_index(&bare_world, bare_entity, "#f");
    pointer_frame(&mut bare_world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut bare_world);

    assert!(
        node_glyphs(&bare_world, bare_entity, bare_input).is_empty(),
        "a field with no placeholder derives nothing to paint"
    );
    assert_eq!(caret_x(&bare_world, bare_entity, bare_input), hinted_caret);
}

#[test]
fn typing_a_value_takes_the_display_back_from_the_placeholder() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut world);
    assert!(
        painted_muted_glyphs(&world) > 0,
        "the field starts out showing its hint"
    );

    type_frame(&mut world, [20.0, 14.0], "Ada");
    placeholder_frame(&mut world);

    assert_eq!(
        canvas(&world, entity).direct_text_content(input).as_deref(),
        Some("Ada")
    );
    assert_eq!(
        derived_text(&world, entity, input).as_deref(),
        Some("Ada"),
        "the value takes the display the hint had"
    );
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "a populated field paints what it holds");
    assert!(
        !glyphs.iter().any(is_muted),
        "a value is not a hint: it paints at the field's own colour"
    );
    assert_eq!(
        painted_muted_glyphs(&world),
        0,
        "no muted hint survives alongside a committed value"
    );
}

#[test]
fn clearing_a_value_brings_the_placeholder_back() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    type_frame(&mut world, [20.0, 14.0], "A");
    placeholder_frame(&mut world);
    let valued = node_glyphs(&world, entity, input);
    assert!(
        !valued.is_empty(),
        "the value took the display from the hint"
    );
    assert!(!valued.iter().any(is_muted));

    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert!(
            state
                .direct_text_content(input)
                .unwrap_or_default()
                .is_empty(),
            "backspacing the last character empties the committed value"
        );
        assert_eq!(state.selection().caret(), 0);
    }
    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "an emptied field shows its hint again");
    assert!(glyphs.iter().all(is_muted));
}

#[test]
fn an_ime_preedit_takes_the_display_and_cancelling_it_restores_the_hint() {
    use acacia_window::WindowTextEvent;

    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [
            WindowTextEvent::CompositionStarted,
            WindowTextEvent::CompositionUpdated {
                text: "ni".to_owned(),
                selection: None,
            },
        ],
    );
    placeholder_frame(&mut world);

    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("ni"));
    assert_eq!(canvas(&world, entity).direct_text_content(input), None);
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty());
    assert!(
        !glyphs.iter().any(is_muted),
        "a preedit is text the user is entering, not a hint"
    );

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [WindowTextEvent::CompositionEnded],
    );
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert!(state.composition().is_none());
        assert_eq!(state.direct_text_content(input), None);
    }
    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));
    let glyphs = node_glyphs(&world, entity, input);
    assert!(
        !glyphs.is_empty() && glyphs.iter().all(is_muted),
        "cancelling a composition on an empty field restores the muted hint"
    );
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
    let mut fonts = UiFontAssets::new();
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
            state.nodes[input as usize]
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
            state.nodes[input as usize]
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
    use acacia_loader::{AssetError, Handle, HandleState};
    use acacia_ui_text::Font;
    for terminal in [
        HandleState::Loaded,
        HandleState::Failed,
        HandleState::Missing,
    ] {
        let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
        let input = node_index(&world, entity, "#f");
        let handle = Handle::<Font>::new(acacia_core::AssetId::new());
        let mut fonts = UiFontAssets::new();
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
            HandleState::Loaded => handle.set_loaded(Font {
                bytes: Vec::new(),
                family: String::new(),
                weight: 400,
                style: acacia_ui_text::FontStyle::Normal,
                stretch: Default::default(),
            }),
            HandleState::Failed => handle.set_failed(std::sync::Arc::new(AssetError::Deserialize(
                "invalid font".into(),
            ))),
            HandleState::Missing => handle.set_missing(),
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
fn an_inherited_placeholder_color_paints_the_hint_as_authored() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
body { placeholder-color: #00ff00; }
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
        "the authored colour replaces the muted text colour: {:?}",
        glyphs.first().map(|glyph| glyph.color)
    );
}
