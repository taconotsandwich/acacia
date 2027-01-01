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
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let body = UIWorldViews::new(&world).tree(state).parent(first).unwrap();
    assert!(!state.inline_layout.contexts.contains_key(&body));
    let first_rect = state.layout_rect(&world, first).unwrap();
    let second_rect = state.layout_rect(&world, second).unwrap();
    assert!(second_rect.y() >= first_rect.y() + first_rect.height() - 0.5);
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
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    let text = view.children(line)[0];
    let source = view.text(text).expect("authored text");
    let shaped = view.shaped_text(text).expect("inline text should keep a shape");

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

#[test]
fn restyling_one_element_does_not_reshape_other_inline_contexts() {
    let (mut world, entity) = input_canvas(TWO_CONTEXTS, 640, 160);
    let restyled = node_index(&world, entity, "#restyled");
    let untouched = node_index(&world, entity, "#untouched");
    let (restyled_text, untouched_text, narrow) = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        let restyled_text = view.children(restyled)[0];
        let narrow = view.shaped_text(restyled_text).unwrap().width;
        (restyled_text, view.children(untouched)[0], narrow)
    };
    crate::test_support::take();

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.write_class_slot(world, restyled, "big", true);
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let work = crate::test_support::take();
    assert!(
        work.contains(&crate::test_support::Work::Shape(restyled_text)),
        "the restyled context is shaped again"
    );
    assert!(
        !work.contains(&crate::test_support::Work::Shape(untouched_text)),
        "a context nothing it reads has moved keeps its shapes"
    );
    let state = canvas(&world, entity);
    assert!(state.shaped_text(&world, restyled_text).unwrap().width > narrow);
    let moved = state.layout_rect(&world, untouched).unwrap();
    assert!(
        moved.y() >= 36.0 - 0.5,
        "the kept context is placed where it now sits: {moved:?}"
    );
    assert!(state.shaped_text(&world, untouched_text).is_some());
}

#[test]
fn a_font_the_database_gains_reshapes_every_kept_inline_context() {
    let (mut world, entity) = input_canvas(TWO_CONTEXTS, 640, 160);
    let untouched = node_index(&world, entity, "#untouched");
    let text = UIWorldViews::new(&world)
        .tree(&canvas(&world, entity))
        .children(untouched)[0];
    crate::test_support::take();

    let mut server = AssetServer::new();
    server.register_loader(acacia_text::FontLoader);
    let id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<acacia_text::Font>(
        id,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../acacia-text/fonts/JetBrainsMono-Regular.ttf"
        )),
    );
    let mut fonts = UIFontAssets::new();
    fonts.catalog_scanned = true;
    fonts.handles.insert(id, handle);
    world.insert_resource(server);
    world.insert_resource(fonts);
    ui_font_asset_sync_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    assert!(
        crate::test_support::take().contains(&crate::test_support::Work::Shape(text)),
        "shapes made before the font arrived are not replayed"
    );
}

#[test]
fn only_a_restyle_its_lines_read_reaches_an_inline_context() {
    let html = r#"<style>
        html, body { margin: 0; width: 400px; }
        #para { width: 300px; font-size: 16px; line-height: 20px; }
        #word.blue { color: blue; }
        #word.offset { text-underline-offset: 3px; }
        </style><body><div id="para">Lead <span id="word">word</span> tail</div></body>"#;
    let (mut world, entity) = input_canvas(html, 400, 300);
    let para = node_index(&world, entity, "#para");
    let word = node_index(&world, entity, "#word");
    let revision = |world: &World| canvas(world, entity).inline_layout.contexts[&para].input_revision;
    let toggle_class = |world: &mut World, class: &str| {
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            assert!(state.write_class_slot(world, word, class, true));
        });
        ui_style_resolution_system(world);
    };
    let before = revision(&world);

    toggle_class(&mut world, "blue");
    assert_eq!(
        revision(&world),
        before,
        "a colour is painted over the lines, not read by them"
    );

    toggle_class(&mut world, "offset");
    assert!(
        revision(&world) > before,
        "an underline offset is placed with the lines, so they read it"
    );
}

#[test]
fn atomic_inline_width_change_invalidates_its_inline_context() {
    let html = r#"<style>
        html, body { margin: 0; width: 400px; }
        #para { width: 300px; font-size: 16px; line-height: 20px; }
        #box { display: inline-block; width: 20px; height: 20px; }
        #box.wide { width: 80px; }
        </style><body><div id="para">Lead <span id="box"></span> tail</div></body>"#;
    let (mut world, entity) = input_canvas(html, 400, 300);
    let para = node_index(&world, entity, "#para");
    let inline_box = node_index(&world, entity, "#box");
    let before = canvas(&world, entity).inline_layout.contexts[&para].input_revision;

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, inline_box, "wide", true));
    });
    ui_style_resolution_system(&mut world);
    let after = canvas(&world, entity).inline_layout.contexts[&para].input_revision;
    assert!(after > before, "changing atomic inline width must invalidate its context");
}
