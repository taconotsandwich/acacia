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
        let title_box = state.layout_rect(title).unwrap();
        assert!(
            title_box.width > 50.0,
            "text must contribute intrinsic width: {title_box:?}"
        );
        assert_close(title_box.x + title_box.width * 0.5, 640.0, "title center");
        let button_box = state.layout_rect(button).unwrap();
        let text = state.dom().node(button).children[0];
        let text_box = state.layout_rect(text).unwrap();
        assert_close(
            text_box.x + text_box.width * 0.5,
            button_box.x + button_box.width * 0.5,
            "button text center",
        );
        assert_close(
            text_box.y + text_box.height * 0.5,
            button_box.y + button_box.height * 0.5,
            "button text middle",
        );
    }
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let element = state.element_handle("title").unwrap();
        crate::set_presentation_text(state, element, "A LONGER MOMENT").unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let state = canvas(&world, entity);
    let title_box = state.layout_rect(title).unwrap();
    assert_close(
        title_box.x + title_box.width * 0.5,
        640.0,
        "changed title center",
    );
    let text = state.dom().node(title).children[0];
    let text_width = state.layout_rect(text).unwrap().width;
    assert!(
        title_box.width >= text_width && title_box.width - text_width < 1.0,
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
    let block_text = state.dom().node(block).children[0];
    let rect = state.layout_rect(block_text).unwrap();
    assert_close(
        rect.x + rect.width * 0.5,
        state.layout_rect(block).unwrap().x + 90.0,
        "block text center",
    );
    let wrapped_text = state.dom().node(wrapped).children[0];
    let shaped = state.shaped_text.get(&wrapped_text).unwrap();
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
        state.layout_rect(wrapped).unwrap().height,
        shaped.height,
        "wrapped intrinsic height",
    );
}
