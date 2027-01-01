#[test]
fn inline_text_under_hidden_page_is_not_shaped_and_returns_when_shown() {
    let html = r#"
        <style>
            #page { display: none; }
            #page.shown:not([hidden]) { display: block; }
            #text { display: block; width: 180px; }
        </style>
        <section id="page"><p id="text">A hidden practice page</p></section>
    "#;
    let (mut world, entity) = input_canvas(html, 640, 480);
    let page = node_index(&world, entity, "#page");
    let paragraph = node_index(&world, entity, "#text");
    let text = UIWorldViews::new(&world)
        .tree(&canvas(&world, entity))
        .children(paragraph)[0];
    assert!(canvas(&world, entity).shaped_text(&world, text).is_none());
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let element = state.element_handle(world, "page").unwrap();
        crate::set_presentation_class(world, state, element, "shown", true).unwrap();
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert!(canvas(&world, entity).shaped_text(&world, text).unwrap().width > 0.0);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.set_hidden_slot(world, page, true);
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert!(canvas(&world, entity).shaped_text(&world, text).is_none());
}

#[test]
fn hidden_inline_span_does_not_take_space_but_visibility_hidden_does() {
    let html = r#"
        <style>
            p { display: block; width: max-content; }
            #removed { display: none; }
            #invisible { visibility: hidden; }
        </style>
        <p id="actual">before<span id="removed">THIS MUST NOT TAKE SPACE</span>after</p>
        <p id="expected">beforeafter</p>
        <p id="retained">before<span id="invisible">retained</span>after</p>
    "#;
    let (world, entity) = input_canvas(html, 640, 480);
    let state = canvas(&world, entity);
    let width = |selector| {
        let node = node_index(&world, entity, selector);
        state.layout_rect(&world, node).unwrap().width()
    };
    assert_close(width("#actual"), width("#expected"), "hidden span width");
    assert!(width("#retained") > width("#expected"));
}

#[test]
fn intrinsic_inline_text_sizes_and_centers_its_flex_item() {
    let html = r#"
        <style>
            html, body { width: 100%; height: 100%; margin: 0; }
            body { display: flex; flex-direction: column; align-items: center; }
            #title { display: flex; font-size: 32px; }
            #button { display: flex; width: 360px; height: 48px;
                justify-content: center; align-items: center; font-size: 20px; }
        </style>
        <div id="title">MOMENT</div><button id="button">START</button>
    "#;
    let (mut world, entity) = input_canvas(html, 1280, 720);
    let title = node_index(&world, entity, "#title");
    let button = node_index(&world, entity, "#button");
    {
        let state = canvas(&world, entity);
        let title_box = state.layout_rect(&world, title).unwrap();
        assert!(
            title_box.width() > 50.0,
            "text must contribute intrinsic width: {title_box:?}"
        );
        assert_close(title_box.x() + title_box.width() * 0.5, 640.0, "title center");
        let button_box = state.layout_rect(&world, button).unwrap();
        let text = UIWorldViews::new(&world).tree(&state).children(button)[0];
        let text_box = state.layout_rect(&world, text).unwrap();
        assert_close(
            text_box.x() + text_box.width() * 0.5,
            button_box.x() + button_box.width() * 0.5,
            "button text center",
        );
        assert_close(
            text_box.y() + text_box.height() * 0.5,
            button_box.y() + button_box.height() * 0.5,
            "button text middle",
        );
    }
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let element = state.element_handle(world, "title").unwrap();
        crate::set_presentation_text(world, state, element, "A LONGER MOMENT").unwrap();
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let state = canvas(&world, entity);
    let title_box = state.layout_rect(&world, title).unwrap();
    assert_close(
        title_box.x() + title_box.width() * 0.5,
        640.0,
        "changed title center",
    );
    let text = UIWorldViews::new(&world).tree(&state).children(title)[0];
    let text_width = state.layout_rect(&world, text).unwrap().width();
    assert!(
        title_box.width() >= text_width && title_box.width() - text_width < 1.0,
        "intrinsic width rounds outward to a pixel"
    );
}

#[test]
fn intrinsic_inline_text_preserves_block_alignment_and_constrained_wrapping() {
    let html = r#"
        <style>
            html, body { width: 100%; height: 100%; margin: 0; }
            body { display: flex; flex-direction: column; align-items: center; }
            #block { display: block; width: 180px; text-align: center; font-size: 20px; }
            #wrapped { display: flex; width: 90px; font-size: 20px; line-height: 24px; }
        </style>
        <div id="block">CENTER</div>
        <div id="wrapped">one two three four five six</div>
    "#;
    let (world, entity) = input_canvas(html, 640, 480);
    let block = node_index(&world, entity, "#block");
    let wrapped = node_index(&world, entity, "#wrapped");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let block_text = view.children(block)[0];
    let rect = state.layout_rect(&world, block_text).unwrap();
    assert_close(
        rect.x() + rect.width() * 0.5,
        state.layout_rect(&world, block).unwrap().x() + 90.0,
        "block text center",
    );
    let wrapped_text = view.children(wrapped)[0];
    let shaped = view.shaped_text(wrapped_text).unwrap();
    assert!(
        shaped.lines.len() > 1,
        "max-content measurement must not disable wrapping"
    );
    assert!(
        shaped.width <= 90.5,
        "wrapped text must fit its final box: {}",
        shaped.width
    );
    assert_close(
        state.layout_rect(&world, wrapped).unwrap().height(),
        shaped.height,
        "wrapped intrinsic height",
    );
}

#[test]
fn intrinsic_inline_text_stretches_across_column_flex_content() {
    let html = r#"
        <style>
            html, body { width: 100%; height: 100%; margin: 0; }
            body { display: flex; flex-direction: column; align-items: flex-start; }
            .column { display: flex; flex-direction: column; width: 180px; font-size: 20px; }
            #center { text-align: center; }
            #right { text-align: right; }
            #reverse { flex-direction: column-reverse; text-align: right; }
        </style>
        <div id="center" class="column">CENTER</div>
        <div id="right" class="column">RIGHT</div>
        <div id="reverse" class="column">REVERSE</div>
    "#;
    let (world, entity) = input_canvas(html, 640, 480);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    for (selector, fraction) in [("#center", 0.5), ("#right", 1.0), ("#reverse", 1.0)] {
        let owner = node_index(&world, entity, selector);
        let text = view.children(owner)[0];
        let owner_rect = state.layout_rect(&world, owner).unwrap();
        let text_rect = state.layout_rect(&world, text).unwrap();
        assert_close(
            text_rect.x() + text_rect.width() * fraction,
            owner_rect.x() + owner_rect.width() * fraction,
            selector,
        );
    }
}

#[test]
fn intrinsic_inline_text_keeps_explicit_column_item_alignment() {
    let html = r#"
        <style>
            html, body { width: 100%; height: 100%; margin: 0; }
            body { display: flex; flex-direction: column; align-items: flex-start; }
            .column { display: flex; flex-direction: column; width: 180px; font-size: 20px; }
            #start { align-items: flex-start; text-align: right; }
            #center { align-items: center; text-align: right; }
            #end { align-items: flex-end; text-align: left; }
        </style>
        <div id="start" class="column">START</div>
        <div id="center" class="column">CENTER</div>
        <div id="end" class="column">END</div>
    "#;
    let (world, entity) = input_canvas(html, 640, 480);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    for (selector, fraction) in [("#start", 0.0), ("#center", 0.5), ("#end", 1.0)] {
        let owner = node_index(&world, entity, selector);
        let text = view.children(owner)[0];
        let owner_rect = state.layout_rect(&world, owner).unwrap();
        let text_rect = state.layout_rect(&world, text).unwrap();
        assert!(
            !state.inline_layout.contexts.contains_key(&owner),
            "flex container must not establish an inline formatting context"
        );
        assert!(text_rect.width() < owner_rect.width() * 0.75);
        // The intrinsic box rounds outward, so alignment inside it can move
        // the glyph edge by less than one pixel.
        let actual = text_rect.x() + text_rect.width() * fraction;
        let expected = owner_rect.x() + owner_rect.width() * fraction;
        assert!(
            (actual - expected).abs() < 1.0,
            "{selector}: {actual} != {expected}"
        );
    }
}

#[test]
fn intrinsic_inline_text_aligns_within_its_grid_track() {
    let html = r#"
        <style>
            html, body { width: 100%; height: 100%; margin: 0; }
            body { display: flex; flex-direction: column; align-items: flex-start; }
            .grid { display: grid; width: 180px; grid-template-columns: 120px 60px;
                font-size: 20px; }
            #center { text-align: center; }
            #right { text-align: right; }
        </style>
        <div id="center" class="grid">CENTER</div>
        <div id="right" class="grid">RIGHT</div>
    "#;
    let (world, entity) = input_canvas(html, 640, 480);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    for (selector, fraction) in [("#center", 0.5), ("#right", 1.0)] {
        let owner = node_index(&world, entity, selector);
        let text = view.children(owner)[0];
        let owner_rect = state.layout_rect(&world, owner).unwrap();
        let text_rect = state.layout_rect(&world, text).unwrap();
        assert_close(
            text_rect.x() + text_rect.width() * fraction,
            owner_rect.x() + 120.0 * fraction,
            selector,
        );
    }
}

#[test]
fn intrinsic_inline_text_sizes_auto_width_column_and_grid_owners() {
    let html = r#"
        <style>
            html, body { width: 100%; height: 100%; margin: 0; }
            body { display: flex; flex-direction: column; align-items: center; }
            #column { display: flex; flex-direction: column; font-size: 20px; }
            #grid { display: grid; font-size: 20px; }
        </style>
        <div id="column">COLUMN</div><div id="grid">GRID</div>
    "#;
    let (mut world, entity) = input_canvas(html, 640, 480);
    for updated in [false, true] {
        if updated {
            crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
                for id in ["column", "grid"] {
                    let element = state.element_handle(world, id).unwrap();
                    crate::set_presentation_text(world, state, element, "LONGER INTRINSIC TEXT").unwrap();
                }
            });
            ui_style_resolution_system(&mut world);
            ui_layout_system(&mut world);
        }
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        for selector in ["#column", "#grid"] {
            let owner = node_index(&world, entity, selector);
            let text = view.children(owner)[0];
            let owner_rect = state.layout_rect(&world, owner).unwrap();
            let text_rect = state.layout_rect(&world, text).unwrap();
            assert!(text_rect.width() > 20.0);
            assert!(
                owner_rect.width() >= text_rect.width() && owner_rect.width() - text_rect.width() < 1.0,
                "{selector} updated={updated}: owner={owner_rect:?}, text={text_rect:?}"
            );
            assert_close(owner_rect.x() + owner_rect.width() * 0.5, 320.0, selector);
        }
    }
}

#[test]
fn shrink_to_fit_blocks_with_text_are_as_wide_as_the_text() {
    let html = r#"
        <style>
            html, body { margin: 0; width: 800px; height: 600px; }
            div { display: block; font-size: 16px; }
            #reference { width: max-content; }
            #fit { width: fit-content; }
            #floated { float: left; }
            #absolute { position: absolute; left: 0; top: 100px; }
            #column { display: flex; flex-direction: column; align-items: center; width: 400px; }
            #start { display: flex; flex-direction: column; align-items: start; width: 400px; }
            #tip { margin: 0; }
        </style>
        <div id="reference">No projects yet</div>
        <div id="fit">No projects yet</div>
        <div id="floated">No projects yet</div>
        <div id="absolute">No projects yet</div>
        <div id="column"><div id="centred">No projects yet</div></div>
        <div id="start"><div id="started">No projects yet</div></div>
        <div id="tip" popover="manual">No projects yet</div>
    "#;
    let (mut world, entity) = input_canvas(html, 800, 600);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let tip = state.element_handle(world, "tip").unwrap();
        assert!(crate::try_presentation_open_popup(world, state, None, entity, tip, None).unwrap());
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);

    let state = canvas(&world, entity);
    let width = |selector| {
        let node = node_index(&world, entity, selector);
        state.layout_rect(&world, node).unwrap().width()
    };
    let text = width("#reference");
    assert!(text > 50.0 && text < 400.0, "the text has a width of its own: {text}");
    for selector in ["#fit", "#floated", "#absolute", "#centred", "#started", "#tip"] {
        assert_close(width(selector), text, selector);
    }
}
