#[test]
fn field_content_padding_positions_placeholder_value_caret_and_pointer_together() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #f { width:200px; height:60px; box-sizing:border-box;
            padding:4px 14px; border-width:2px; border-style:solid; border-color:red;
            font-size:20px; line-height:24px; }
        </style><input id="f" placeholder="NAME">"#;
    let (mut world, entity) = input_canvas(html, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);
    {
        let state = canvas(&world, entity);
        let shape = state.shaped_text(&world, input).unwrap();
        let glyph = shape
            .lines
            .iter()
            .flat_map(|line| &line.glyphs)
            .find(|glyph| glyph.width > 0.0)
            .unwrap();
        let painted = node_glyphs(&world, entity, input);
        assert_close(
            painted[0].position[0] - glyph.x - glyph.raster_offset[0],
            16.0,
            "placeholder content x",
        );
        assert_close(
            painted[0].position[1] - glyph.y - glyph.raster_offset[1],
            18.0,
            "placeholder content y",
        );
    }
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    type_frame(&mut world, [20.0, 14.0], "abcdef");
    key_frame(&mut world, [20.0, 14.0], &[]);
    assert_close(
        caret_x_at(&mut world, entity, input, 0),
        16.0,
        "caret content x",
    );
    let x = caret_x_at(&mut world, entity, input, 3);
    let platform_caret =
        acacia_ui_mount::systems::controls::text_input_caret_rect(&world, &canvas(&world, entity), input).unwrap();
    assert_close(platform_caret.x(), x, "platform caret x");
    assert_close(platform_caret.y(), 18.0, "platform caret y");
    tap_keys(&mut world, &[], &["End"]);
    pointer_frame(&mut world, [x, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 3);
}

#[test]
fn field_content_keeps_the_caret_of_a_focused_overflowing_field_in_view() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #f { width:100px; height:30px; box-sizing:border-box;
            padding:0 10px; border-width:0; font-size:20px; line-height:24px;
            overflow:hidden; }
        </style><input id="f">"#;
    let (mut world, entity) = input_canvas(html, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    type_frame(&mut world, [20.0, 14.0], "abcdefghijklmnop");
    key_frame(&mut world, [20.0, 14.0], &[]);
    placeholder_frame(&mut world);
    let end = caret_x(&world, entity, input);
    assert!(
        end > 80.0 && end <= 90.0,
        "the caret at the end stays inside the content box: {end}"
    );
    let state = canvas(&world, entity);
    let platform_caret = acacia_ui_mount::systems::controls::text_input_caret_rect(&world, &state, input).unwrap();
    assert_close(platform_caret.x(), end, "platform caret x");
    let hit = acacia_ui_mount::systems::controls::text_input_hit(&world, &state, input, [20.0, 14.0]).unwrap();
    assert!(
        hit.offset > 4,
        "a press hits the scrolled text it lands on: {}",
        hit.offset
    );
    drop(state);
    tap_keys(&mut world, &[], &["Home"]);
    placeholder_frame(&mut world);
    assert_close(caret_x(&world, entity, input), 10.0, "caret at the start");
}

#[test]
fn field_glyphs_caret_selection_and_decorations_share_the_line_baseline() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #f { width:200px; height:60px; translate:0 0.4px;
             font-size:20px; line-height:24px; text-decoration:underline line-through; }
        </style><input id="f">"#;
    let (mut world, entity) = input_canvas(html, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 14.0], &[]);
    type_frame(&mut world, [20.0, 14.0], "abcdef");
    key_frame(&mut world, [20.0, 14.0], &[]);
    for selecting in [false, true] {
        if selecting {
            tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
        }
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        let geometry = state.geometry_cache.get(input).unwrap();
        assert!(!geometry.text_baselines.is_empty());
        let baseline = geometry.text_baselines[&0];
        assert!(!geometry.control_rect_baselines.is_empty(), "caret or selection must paint");
        assert!(!geometry.rect_baselines.is_empty(), "underline must paint");
        assert!(!geometry.over_text_rect_baselines.is_empty(), "strike must paint");
        for baselines in [&geometry.text_baselines, &geometry.control_rect_baselines,
            &geometry.rect_baselines, &geometry.over_text_rect_baselines] {
            assert!(baselines.values().all(|value| *value == baseline));
        }
        let list = world.resource::<UIDrawList>();
        assert!(list.text_baselines.values().all(|value| *value == baseline));
        assert!(list.rect_baselines.values().all(|value| *value == baseline));
    }
}

#[test]
fn multiline_caret_keeps_its_line_with_fractional_line_heights() {
    for height in [23.1, 23.2, 23.3] {
        let html = format!(r#"<style>
            html, body {{ width:100%; height:100%; margin:0; }}
            #f {{ width:200px; height:100px; padding-top:0.4px;
                  font-size:20px; line-height:{height}px; }}
            </style><textarea id="f"></textarea>"#);
        let (mut world, entity) = input_canvas(&html, 300, 200);
        let input = node_index(&world, entity, "#f");
        pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
        pointer_frame(&mut world, [20.0, 14.0], &[]);
        type_frame(&mut world, [20.0, 14.0], "first\nsecond");
        key_frame(&mut world, [20.0, 14.0], &[]);
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        let geometry = state.geometry_cache.get(input).unwrap();
        let baseline = geometry.text_baselines[&(geometry.text.len() - 1)];
        assert!(!geometry.control_rect_baselines.is_empty());
        assert!(geometry.control_rect_baselines.values().all(|value| *value == baseline));
    }
}

#[test]
fn placeholder_caret_follows_the_display_baseline_without_using_hint_text() {
    for markup in [
        r#"<input id="f" placeholder="NAME">"#,
        r#"<textarea id="f" placeholder="NAME"></textarea>"#,
    ] {
        let html = format!(r#"<style>
            html, body {{ width:100%; height:100%; margin:0; padding:0; }}
            #f {{ width:200px; height:60px; padding:0; border-width:0;
                  font-size:20px; line-height:24px; text-align:center;
                  translate:0 0.4px; }}
            </style>{markup}"#);
        let (mut world, entity) = input_canvas(&html, 300, 100);
        let input = node_index(&world, entity, "#f");
        placeholder_frame(&mut world);
        pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
        pointer_frame(&mut world, [20.0, 14.0], &[]);
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        let geometry = state.geometry_cache.get(input).unwrap();
        let baseline = geometry.text_baselines[&0];
        let caret = acacia_ui_mount::systems::controls::text_input_caret_rect(&world, &state, input).unwrap();
        assert_close(geometry.control_rects[0].position[0], caret.x(), "empty-value caret x");
        assert_eq!(state.selection(&world).caret(), 0);
        let hit = acacia_ui_mount::systems::controls::text_input_hit(
            &world,
            &state,
            input,
            [caret.x(), caret.y() + caret.height() * 0.5],
        )
        .unwrap();
        assert_eq!(hit.offset, 0, "the placeholder remains display text");
        assert_eq!(geometry.control_rect_baselines.get(&0).copied(), Some(baseline),
            "the caret must follow the displayed placeholder line for {markup}");
    }
}

#[test]
fn empty_carets_stay_on_the_first_display_line_when_text_arrives() {
    for markup in [
        r#"<input id="f" placeholder="NAME">"#,
        r#"<textarea id="f" placeholder="NAME"></textarea>"#,
    ] {
        let html = format!(r#"<style>
            html, body {{ width:100%; height:100%; margin:0; padding:0; }}
            #f {{ width:200px; height:60px; padding:0; border-width:0;
                  font-size:20px; line-height:24px; }}
            </style>{markup}"#);
        let (mut world, entity) = input_canvas(&html, 300, 100);
        let input = node_index(&world, entity, "#f");
        placeholder_frame(&mut world);
        pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
        pointer_frame(&mut world, [20.0, 14.0], &[]);
        placeholder_frame(&mut world);
        let empty =
            acacia_ui_mount::systems::controls::text_input_caret_rect(&world, &canvas(&world, entity), input).unwrap();
        assert_close(empty.y(), painted_line_top(&world, entity, input),
            "empty caret must share the displayed first line");
        holding(&mut world, entity, "abc");
        placeholder_frame(&mut world);
        let filled =
            acacia_ui_mount::systems::controls::text_input_caret_rect(&world, &canvas(&world, entity), input).unwrap();
        assert_close(filled.y(), painted_line_top(&world, entity, input), "filled caret line");
        assert_close(empty.y(), filled.y(), "typing must not move the caret to another line");
        assert_close(empty.height(), filled.height(), "caret line height");
    }
}
