#[test]
fn field_content_width_wraps_multiline_text_inside_padding() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #f { width:180px; height:150px; box-sizing:border-box;
            padding:4px 40px; border-width:2px; font-size:20px; line-height:24px; }
        </style><textarea id="f"></textarea>"#;
    let (mut world, entity) = input_canvas(html, 300, 200);
    let input = node_index(&world, entity, "#f");
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let element = state.element_handle("f").unwrap();
        acacia_ui_mount::set_presentation_text(state, element, "one two three four five").unwrap();
    }
    placeholder_frame(&mut world);
    let state = canvas(&world, entity);
    let shape = state.shaped_text.get(&input).unwrap();
    assert!(shape.lines.len() > 1);
    assert!(
        shape.width <= 96.5,
        "text must wrap to content width: {}",
        shape.width
    );
}

#[test]
fn field_content_transform_keeps_pointer_and_platform_caret_on_the_painted_text() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #f { width:200px; height:60px; padding:4px 14px; border-width:2px;
            font-size:20px; line-height:24px; transform-origin:0 0;
            transform:translate(20px, 20px) scale(2); }
        </style><input id="f">"#;
    let (mut world, entity) = input_canvas(html, 600, 300);
    let input = node_index(&world, entity, "#f");
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let element = state.element_handle("f").unwrap();
        acacia_ui_mount::set_presentation_text(state, element, "abcdef").unwrap();
    }
    placeholder_frame(&mut world);
    let state = canvas(&world, entity);
    let caret = acacia_ui_mount::systems::controls::text_input_caret_rect(&state, input).unwrap();
    assert_close(caret.x, 52.0, "transformed padded caret x");
    assert_close(caret.y, 68.0, "transformed padded caret y");
    let shape = state.shaped_text.get(&input).unwrap();
    let next = shape
        .caret_rect("abcdef", 1, acacia_ui_text::TextAffinity::Downstream)
        .unwrap();
    let hit = acacia_ui_mount::systems::controls::text_input_hit(&state, input, [52.0 + 2.0 * next.x, 69.0])
        .unwrap();
    assert_eq!(
        hit.offset, 1,
        "the transformed painted caret must hit the same character"
    );
}

/// How far below the canvas top `node` painted the top of its first line: where
/// its first visible glyph landed, less where that glyph sits inside the shape.
pub(in crate::systems) fn painted_line_top(world: &World, entity: acacia_core::Entity, node: u32) -> f32 {
    let state = canvas(world, entity);
    let glyph = state
        .shaped_text
        .get(&node)
        .unwrap()
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .find(|glyph| glyph.width > 0.0)
        .copied()
        .unwrap();
    let painted = node_glyphs(world, entity, node);
    painted[0].position[1] - glyph.y - glyph.raster_offset[1]
}

/// A 60 px border box less 2 px of border and 4 px of padding each side leaves
/// a 48 px content box from y 6; a 24 px line centred in it stands at 18.
const CENTRED_FIELD: &str = r#"<style>
    html, body { width:100%; height:100%; margin:0; }
    #f { width:200px; height:60px; box-sizing:border-box;
        padding:4px 14px; border-width:2px; font-size:20px; line-height:24px; }
    </style><input id="f">"#;

pub(in crate::systems) fn holding(world: &mut World, entity: acacia_core::Entity, text: &str) {
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    let element = state.element_handle("f").unwrap();
    acacia_ui_mount::set_presentation_text(state, element, text).unwrap();
}

#[test]
fn field_content_centres_single_line_text_in_the_content_box() {
    let (mut world, entity) = input_canvas(CENTRED_FIELD, 300, 100);
    let input = node_index(&world, entity, "#f");
    holding(&mut world, entity, "abcdef");
    placeholder_frame(&mut world);
    assert_close(
        painted_line_top(&world, entity, input),
        18.0,
        "painted line top",
    );
    let state = canvas(&world, entity);
    let caret = acacia_ui_mount::systems::controls::text_input_caret_rect(&state, input).unwrap();
    assert_close(caret.y, 18.0, "platform caret y");
    assert_close(caret.height, 24.0, "platform caret height");
    let shape = state.shaped_text.get(&input).unwrap();
    let third = shape
        .caret_rect("abcdef", 3, acacia_ui_text::TextAffinity::Downstream)
        .unwrap();
    let hit =
        acacia_ui_mount::systems::controls::text_input_hit(&state, input, [16.0 + third.x + 1.0, 30.0])
            .unwrap();
    assert_eq!(hit.offset, 3, "a press on the painted line hits its text");
}

#[test]
fn field_content_empty_and_filled_carets_share_one_centre_line() {
    let (mut world, entity) = input_canvas(CENTRED_FIELD, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);
    let centre = |world: &World| {
        let caret =
            acacia_ui_mount::systems::controls::text_input_caret_rect(&canvas(world, entity), input)
                .unwrap();
        caret.y + caret.height * 0.5
    };
    let empty = centre(&world);
    holding(&mut world, entity, "abc");
    placeholder_frame(&mut world);
    let filled = centre(&world);
    assert_close(empty, 30.0, "empty caret centre");
    assert_close(filled, empty, "filled caret centre");
}

#[test]
fn field_content_empty_and_filled_carets_stand_one_line_high() {
    let (mut world, entity) = input_canvas(CENTRED_FIELD, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);
    let height = |world: &World| {
        acacia_ui_mount::systems::controls::text_input_caret_rect(&canvas(world, entity), input)
            .unwrap()
            .height
    };
    let empty = height(&world);
    holding(&mut world, entity, "abc");
    placeholder_frame(&mut world);
    let filled = height(&world);
    assert_close(filled, 24.0, "filled caret height is the line height");
    assert_close(empty, filled, "empty caret height is the line height");
}

#[test]
fn field_content_keeps_textarea_text_at_the_content_top() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #f { width:200px; height:120px; box-sizing:border-box;
            padding:4px 14px; border-width:2px; font-size:20px; line-height:24px; }
        </style><textarea id="f"></textarea>"#;
    let (mut world, entity) = input_canvas(html, 300, 200);
    let input = node_index(&world, entity, "#f");
    holding(&mut world, entity, "abc");
    placeholder_frame(&mut world);
    assert_close(
        painted_line_top(&world, entity, input),
        6.0,
        "textarea line top",
    );
    let caret =
        acacia_ui_mount::systems::controls::text_input_caret_rect(&canvas(&world, entity), input).unwrap();
    assert_close(caret.y, 6.0, "textarea caret y");
}
