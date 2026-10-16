fn assert_close(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= 0.5,
        "{label}: expected {expected}, got {actual}"
    );
}

#[test]
fn mixed_text_and_inline_element_share_source_order() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            #mixed {
                display: flex;
                width: 500px;
                font-size: 20px;
                line-height: 24px;
                color: #ff0000;
            }
            #middle { color: #00ff00; font-weight: 700; }
        </style>
        <div id="mixed">before<span id="middle">middle</span>after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 640, 160);
    let mixed = node_index(&world, entity, "#mixed");
    let middle = node_index(&world, entity, "#middle");

    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let children = &state.dom().node(mixed).children;
        assert_eq!(children.len(), 3);
        let before = children[0];
        let after = children[2];
        let middle_text = state.dom().node(middle).children[0];
        assert!(state.dom().node(before).is_text());
        assert!(state.dom().node(after).is_text());

        let before_rect = state.layout_rect(before).unwrap();
        let middle_rect = state.layout_rect(middle_text).unwrap();
        let after_rect = state.layout_rect(after).unwrap();
        assert_close(before_rect.y, middle_rect.y, "before/middle line");
        assert_close(middle_rect.y, after_rect.y, "middle/after line");
        assert!(before_rect.x + before_rect.width <= middle_rect.x + 0.5);
        assert!(middle_rect.x + middle_rect.width <= after_rect.x + 0.5);

        assert_eq!(
            state.nodes[middle_text as usize].computed_style.font_weight,
            700
        );
        let middle_shape = state.shaped_text.get(&middle_text).unwrap();
        assert_eq!(middle_shape.lines.len(), 1);
        assert_close(middle_shape.width, middle_rect.width, "middle shape width");
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UiDrawList>();
    assert!(draw_list
        .text_instances
        .iter()
        .any(|glyph| glyph.color[0] > 0.9 && glyph.color[1] < 0.1));
    assert!(draw_list
        .text_instances
        .iter()
        .any(|glyph| glyph.color[0] < 0.1 && glyph.color[1] > 0.9));
}

#[test]
fn wrapping_inline_element_uses_exact_fragments_for_layout_paint_and_hit_test() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            #mixed {
                display: flex;
                width: 110px;
                font-size: 18px;
                line-height: 22px;
            }
            #middle { background-color: #00ff00; }
        </style>
        <div id="mixed">before <span id="middle">middle words wrap across lines</span> after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 320, 240);
    let middle = node_index(&world, entity, "#middle");

    let (middle_rect, fragments) = {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let middle_rect = state.layout_rect(middle).unwrap();
        let fragments = state.inline_layout.fragments(middle).to_vec();
        assert!(
            fragments.len() > 1,
            "wrapping inline element should own multiple visual fragments: {fragments:?}"
        );
        let left = fragments
            .iter()
            .map(|fragment| fragment.x)
            .fold(f32::INFINITY, f32::min);
        let top = fragments
            .iter()
            .map(|fragment| fragment.y)
            .fold(f32::INFINITY, f32::min);
        let right = fragments
            .iter()
            .map(|fragment| fragment.x + fragment.width)
            .fold(f32::NEG_INFINITY, f32::max);
        let bottom = fragments
            .iter()
            .map(|fragment| fragment.y + fragment.height)
            .fold(f32::NEG_INFINITY, f32::max);
        assert_close(left, 0.0, "fragment union left");
        assert_close(top, 0.0, "fragment union top");
        assert_close(right, middle_rect.width, "fragment union right");
        assert_close(bottom, middle_rect.height, "fragment union bottom");

        let first = fragments[0];
        let point = [
            middle_rect.x + first.x + first.width * 0.5,
            middle_rect.y + first.y + first.height * 0.5,
        ];
        assert_eq!(hit_test_canvas_at(state, point), Some(middle));
        (middle_rect, fragments)
    };

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UiDrawList>();
    let green_rects: Vec<_> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| rect.color[0] < 0.1 && rect.color[1] > 0.9 && rect.color[2] < 0.1)
        .collect();
    assert_eq!(green_rects.len(), fragments.len());
    for fragment in fragments {
        assert!(green_rects.iter().any(|rect| {
            (rect.position[0] - (middle_rect.x + fragment.x)).abs() <= 0.5
                && (rect.position[1] - (middle_rect.y + fragment.y)).abs() <= 0.5
                && (rect.size[0] - fragment.width).abs() <= 0.5
                && (rect.size[1] - fragment.height).abs() <= 0.5
        }));
    }
}

#[test]
fn formatting_indentation_does_not_create_an_inline_context() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            .block { width: 40px; height: 30px; }
        </style>
        <body>
            <div id="first" class="block"></div>
            <div id="second" class="block"></div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 200, 160);
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let body = state.dom().node(first).parent.unwrap();
    assert!(!state.inline_layout.contexts.contains_key(&body));
    let first_rect = state.layout_rect(first).unwrap();
    let second_rect = state.layout_rect(second).unwrap();
    assert!(second_rect.y >= first_rect.y + first_rect.height - 0.5);
}

#[test]
fn mixed_inline_content_contributes_to_scroll_bounds() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            #viewport {
                position: absolute;
                left: 10px;
                top: 10px;
                width: 100px;
                height: 30px;
                overflow: scroll;
                font-size: 18px;
                line-height: 22px;
            }
        </style>
        <div id="viewport">before <span>middle words wrap across several lines</span> after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 240, 180);
    let viewport = node_index(&world, entity, "#viewport");

    drive_window_wheel(&mut world, [20.0, 20.0], &[], [0.0, -20.0]);
    ui_input_system(&mut world);

    let state = canvas(&world, entity);
    assert!(state.nodes[viewport as usize].scroll_offset[1] > 0.0);
}

#[test]
fn inline_preparation_keeps_shaped_clusters_in_authored_offsets() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            #line {
                display: flex;
                width: 400px;
                font-size: 20px;
                line-height: 24px;
            }
        </style>
        <div id="line">a   b</div>
    "#;
    let (world, entity) = input_canvas(html, 480, 160);
    let line = node_index(&world, entity, "#line");
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let text = state.dom().node(line).children[0];
    let source = state.dom().node(text).text().expect("authored text");
    let shaped = state
        .shaped_text
        .get(&text)
        .expect("inline text should keep a shape");

    // Preparation collapses the three authored spaces into one, so the middle
    // cluster stands for all of them and the trailing letter keeps its
    // authored offset instead of the collapsed one.
    let clusters: Vec<(usize, usize)> = shaped
        .lines
        .iter()
        .flat_map(|shaped_line| shaped_line.glyphs.iter())
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect();
    assert_eq!(clusters, [(0, 1), (1, 4), (4, 5)]);

    // Carets are addressed in authored bytes, so every offset of the source
    // resolves and the order across the collapsed run is preserved.
    let first = &shaped.lines[0];
    let offsets: Vec<f32> = (0..=source.len())
        .map(|caret| first.caret_offset_x(source, caret))
        .collect();
    assert!(offsets.windows(2).all(|pair| pair[1] > pair[0]));
}

/// Where the lines `text` was shaped into live, in what its context `root`
/// keeps from the width it was laid out at. Formatting the context again
/// shapes them into a new allocation.
fn kept_lines(
    world: &World,
    entity: acacia_core::Entity,
    root: u32,
    text: u32,
) -> *const acacia_ui_text::ShapedLine {
    canvas(world, entity)
        .inline_layout
        .formatted
        .laid_out_shape(root, text)
        .expect("a laid-out context keeps what it was formatted into")
        .lines
        .as_ptr()
}

const TWO_CONTEXTS: &str = r#"
    <style>
        html, body { display: flex; width: 100%; height: 100%; margin: 0; }
        body { flex-direction: column; }
        div { font-size: 16px; line-height: 20px; }
        .big { font-size: 30px; line-height: 36px; }
    </style>
    <div id="restyled">restyled words</div>
    <div id="untouched">untouched words</div>
"#;

#[test]
fn restyling_one_element_does_not_reshape_other_inline_contexts() {
    let (mut world, entity) = input_canvas(TWO_CONTEXTS, 640, 160);
    let restyled = node_index(&world, entity, "#restyled");
    let untouched = node_index(&world, entity, "#untouched");
    let (restyled_text, untouched_text, narrow) = {
        let state = canvas(&world, entity);
        let restyled_text = state.dom().node(restyled).children[0];
        let narrow = state.shaped_text[&restyled_text].width;
        (
            restyled_text,
            state.dom().node(untouched).children[0],
            narrow,
        )
    };
    let restyled_lines = kept_lines(&world, entity, restyled, restyled_text);
    let untouched_lines = kept_lines(&world, entity, untouched, untouched_text);

    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .write_class_at(restyled, "big", true);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    assert_ne!(
        kept_lines(&world, entity, restyled, restyled_text),
        restyled_lines,
        "the restyled context is shaped again"
    );
    assert_eq!(
        kept_lines(&world, entity, untouched, untouched_text),
        untouched_lines,
        "a context nothing it reads has moved keeps its shapes"
    );
    let state = canvas(&world, entity);
    assert!(state.shaped_text[&restyled_text].width > narrow);
    let moved = state.layout_rect(untouched).unwrap();
    assert!(
        moved.y >= 36.0 - 0.5,
        "the kept context is placed where it now sits: {moved:?}"
    );
    assert!(state.shaped_text.contains_key(&untouched_text));
}

#[test]
fn a_font_the_database_gains_reshapes_every_kept_inline_context() {
    let (mut world, entity) = input_canvas(TWO_CONTEXTS, 640, 160);
    let untouched = node_index(&world, entity, "#untouched");
    let text = canvas(&world, entity).dom().node(untouched).children[0];
    let lines = kept_lines(&world, entity, untouched, text);

    let mut server = AssetServer::new();
    server.register_loader(acacia_ui_text::FontLoader);
    let id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<acacia_ui_text::Font>(
        id,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf"
        )),
    );
    let mut fonts = UiFontAssets::new();
    fonts.catalog_scanned = true;
    fonts.handles.insert(id, handle);
    world.insert_resource(server);
    world.insert_resource(fonts);
    ui_font_asset_sync_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    assert_ne!(
        kept_lines(&world, entity, untouched, text),
        lines,
        "shapes made before the font arrived are not replayed"
    );
}
