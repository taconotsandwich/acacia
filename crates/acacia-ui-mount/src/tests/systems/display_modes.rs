#[test]
fn display_contents_unboxes_children_into_flex_and_grid_and_toggles_dynamically() {
    let html = r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
        #flex { display: flex; flex-direction: row; width: 200px; height: 40px; }
        #wrap { display: contents; background-color: #ff0000; }
        .flex-item { flex-grow: 1; height: 20px; }
        #grid { display: grid; grid-template-columns: 100px 100px; width: 200px; height: 40px; }
        #gwrap { display: contents; }
        .grid-item { height: 20px; }
    </style></head><body>
        <div id="flex"><div id="wrap">
            <div id="a" class="flex-item"></div><div id="b" class="flex-item"></div>
        </div></div>
        <div id="grid"><div id="gwrap">
            <div id="ga" class="grid-item"></div><div id="gb" class="grid-item"></div>
        </div></div>
    </body></html>"#;

    let (mut world, entity) = input_canvas(html, 300, 200);
    let wrap = node_index(&world, entity, "#wrap");
    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");
    let ga = node_index(&world, entity, "#ga");
    let gb = node_index(&world, entity, "#gb");
    let rect_of = |state: &crate::mounted::MountedUiInstance, idx| {
        let r = crate::systems::coordinates::absolute_layout_rect(
            state.view(),
            &state.layout_tree,
            &state.inline_layout,
            idx,
        )
        .unwrap();
        [r.x, r.y, r.width, r.height]
    };

    {
        let state = canvas(&world, entity);
        assert_rect(rect_of(&state, a), [0.0, 0.0, 100.0, 20.0]);
        assert_rect(rect_of(&state, b), [100.0, 0.0, 100.0, 20.0]);
        assert_rect(rect_of(&state, ga), [0.0, 40.0, 100.0, 20.0]);
        assert_rect(rect_of(&state, gb), [100.0, 40.0, 100.0, 20.0]);
        assert_rect(rect_of(&state, wrap), [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(hit_test_canvas_at(&state, [50.0, 10.0]), Some(a));
        assert_eq!(hit_test_canvas_at(&state, [150.0, 10.0]), Some(b));
    }

    let display_prop = acacia_ui_style::longhand_id("display").expect("display is a longhand");
    let block_val = crate::UiPropertyValue::new(crate::UiPropertyValueData::Keyword(
        acacia_ui_api::UiKeywordId::from_spelling("block"),
    ));
    let contents_val = crate::UiPropertyValue::new(crate::UiPropertyValueData::Keyword(
        acacia_ui_api::UiKeywordId::from_spelling("contents"),
    ));

    // Dynamically switch `#wrap` from `contents` to `block`: `#wrap` becomes a
    // single flex item holding stacked block children `#a` and `#b`.
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state
            .live_node_mut(wrap)
            .unwrap()
            .write_style(display_prop, &block_val, &[])
            .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert_rect(rect_of(&state, a), [0.0, 0.0, 0.0, 20.0]);
        assert_rect(rect_of(&state, b), [0.0, 20.0, 0.0, 20.0]);
    }

    // Switch back to `contents`: `#a` and `#b` unbox directly into `#flex` again.
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state
            .live_node_mut(wrap)
            .unwrap()
            .write_style(display_prop, &contents_val, &[])
            .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert_rect(rect_of(&state, a), [0.0, 0.0, 100.0, 20.0]);
        assert_rect(rect_of(&state, b), [100.0, 0.0, 100.0, 20.0]);
    }
}

#[test]
fn accent_color_drives_checked_toggle_slider_and_progress_fills() {
    let html = r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
        #t { width: 20px; height: 20px; accent-color: #ff0000; }
        #t-auto { width: 20px; height: 20px; }
        #s { width: 100px; height: 10px; accent-color: #00ff00; }
        #p { width: 100px; height: 10px; accent-color: #0000ff; }
    </style></head><body>
        <input id="t" type="checkbox" checked>
        <input id="t-auto" type="checkbox" checked>
        <input id="s" type="range" min="0" max="100" value="50">
        <progress id="p" max="100" value="50"></progress>
    </body></html>"#;

    let (world, entity) = input_canvas(html, 300, 100);
    let t = node_index(&world, entity, "#t");
    let t_auto = node_index(&world, entity, "#t-auto");
    let s = node_index(&world, entity, "#s");
    let p = node_index(&world, entity, "#p");
    let state = canvas(&world, entity);

    let paint_parts = |idx| {
        let mut geo = crate::geometry_cache::NodeGeometry::default();
        let rect = acacia_core::Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 20.0,
        };
        let input = crate::systems::controls::TextInputPaintState {
            shaped: None,
            display_shaped: None,
            text: "",
            focused: false,
            caret: 0,
            caret_shown: false,
            selection: 0..0,
            composition_range: None,
        };
        crate::systems::controls::append_control_parts(&mut geo, state.view(), idx, &rect, &rect, input, 1.0);
        geo
    };

    let t_geo = paint_parts(t);
    assert_close(t_geo.control_rects[0].color[0], 1.0, "toggle accent red");
    assert_close(t_geo.control_rects[0].color[1], 0.0, "toggle accent green");

    let s_geo = paint_parts(s);
    assert_close(s_geo.control_rects[0].color[1], 1.0, "slider accent green");

    let p_geo = paint_parts(p);
    assert_close(p_geo.control_rects[0].color[2], 1.0, "progress accent blue");

    let auto_geo = paint_parts(t_auto);
    assert_close(auto_geo.control_rects[0].color[0], 0.184, "auto accent red");
    assert_close(auto_geo.control_rects[0].color[2], 0.929, "auto accent blue");
}

#[test]
fn slider_and_progress_parts_repaint_their_track_fill_and_thumb() {
    let html = r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
        #s, #p { width: 100px; height: 10px; }
        #s::slider-track { background-color: #ff0000; }
        #s::slider-fill { background-color: #00ff00; }
        #s::slider-thumb { width: 9px; height: 7px; background-color: #0000ff; border-radius: 50%; }
        #p::slider-track { background-color: #ff0000; }
        #p::slider-fill { display: none; }
    </style></head><body>
        <input id="s" type="range" min="0" max="100" value="50">
        <progress id="p" max="100" value="50"></progress>
    </body></html>"#;

    let (world, entity) = input_canvas(html, 300, 100);
    let s = node_index(&world, entity, "#s");
    let p = node_index(&world, entity, "#p");
    let state = canvas(&world, entity);
    let rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 20.0,
    };
    let paint_parts = |idx| {
        let mut geo = crate::geometry_cache::NodeGeometry::default();
        let input = crate::systems::controls::TextInputPaintState {
            shaped: None,
            display_shaped: None,
            text: "",
            focused: false,
            caret: 0,
            caret_shown: false,
            selection: 0..0,
            composition_range: None,
        };
        crate::systems::controls::append_control_parts(&mut geo, state.view(), idx, &rect, &rect, input, 1.0);
        geo.control_rects
    };

    let slider = paint_parts(s);
    assert_eq!(slider.len(), 3, "track, fill and thumb");
    let [track, fill, thumb] = [&slider[0], &slider[1], &slider[2]];
    assert_close(track.color[0], 1.0, "track red");
    assert_close(track.size[0], 100.0, "the track spans the slider");
    assert_close(fill.color[1], 1.0, "fill green");
    assert_close(fill.size[0], 50.0, "the fill stops at the value");
    assert_close(thumb.color[2], 1.0, "thumb blue");
    assert_close(thumb.size[0], 9.0, "thumb width");
    assert_close(thumb.size[1], 7.0, "thumb height");
    assert_close(thumb.position[0], 45.5, "the thumb centres on the value");
    assert_close(thumb.corner_radii[0], 3.5, "thumb corners");

    let progress = paint_parts(p);
    assert_eq!(progress.len(), 1, "display: none hides the fill");
    assert_close(progress[0].color[0], 1.0, "progress track red");
    assert_close(progress[0].size[0], 100.0, "the track spans the bar");
}
