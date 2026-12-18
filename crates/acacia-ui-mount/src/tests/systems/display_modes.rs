#[test]
fn display_contents_unboxes_children_into_flex_and_grid_and_toggles_dynamically() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
        #flex { display: flex; flex-direction: row; width: 200px; height: 40px; }
        #wrap { display: contents; background-color: #ff0000; }
        #wrap.as-block { display: block; }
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
    let rect_of = |state: &crate::mounted::MountedUIInstance, idx| {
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

    // Dynamically switch `#wrap` from `contents` to `block`: `#wrap` becomes a
    // single flex item holding stacked block children `#a` and `#b`.
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        assert!(state.live_node_mut(wrap).unwrap().write_class("as-block", true));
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
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        assert!(state.live_node_mut(wrap).unwrap().write_class("as-block", false));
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
    let html = r#"<!DOCTYPE html><html><head><style>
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
            clip: None,
        };
        crate::systems::controls::append_control_parts(&mut geo, state.view(), idx, &rect, &rect, input, 1.0);
        geo
    };

    let t_geo = paint_parts(t);
    assert_close(t_geo.control_rects[0].color[0], 1.0, "toggle accent red");
    assert_close(t_geo.control_rects[0].color[1], 0.0, "toggle accent green");

    let s_parts = crate::systems::controls::control_part_boxes(
        state.view(),
        s,
        &acacia_core::Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 20.0,
        },
        &acacia_core::Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 20.0,
        },
        1.0,
    );
    assert_close(s_parts[0].style.background_color.g, 1.0, "slider accent green");

    let p_parts = crate::systems::controls::control_part_boxes(
        state.view(),
        p,
        &acacia_core::Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 20.0,
        },
        &acacia_core::Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 20.0,
        },
        1.0,
    );
    assert_close(p_parts[0].style.background_color.b, 1.0, "progress accent blue");

    let auto_geo = paint_parts(t_auto);
    assert_close(auto_geo.control_rects[0].color[0], 0.184, "auto accent red");
    assert_close(auto_geo.control_rects[0].color[2], 0.929, "auto accent blue");
}

#[test]
fn slider_and_progress_parts_repaint_their_track_fill_and_thumb() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
        #s, #p { width: 100px; height: 10px; }
        #s::slider-track { height: 4px; background-color: #ff0000; }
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
    let slider = crate::systems::controls::control_part_boxes(state.view(), s, &rect, &rect, 1.0);
    assert_eq!(slider.len(), 3, "track, fill and thumb");
    let [track, fill, thumb] = [&slider[0], &slider[1], &slider[2]];
    assert_close(track.style.background_color.r, 1.0, "track red");
    assert_close(track.layout.width, 100.0, "the track spans the slider");
    assert_close(track.layout.height, 4.0, "explicit track height is honoured");
    assert_close(track.layout.y, 8.0, "the track centres vertically in the input");
    assert_close(fill.style.background_color.g, 1.0, "fill green");
    assert_close(fill.layout.width, 50.0, "the fill stops at the value");
    assert_close(fill.layout.height, 4.0, "the fill follows the track height");
    assert_close(fill.layout.y, 8.0, "the fill centres in the track");
    assert_close(thumb.style.background_color.b, 1.0, "thumb blue");
    assert_close(thumb.layout.width, 9.0, "thumb width");
    assert_close(thumb.layout.height, 7.0, "thumb height");
    assert_close(thumb.layout.x, 45.5, "the thumb centres on the value");
    assert_close(thumb.layout.y, 6.5, "the thumb centres on the track");
    assert_eq!(
        thumb.style.border_radius.top_left,
        acacia_ui_style::LengthPercentage::Percent(50.0)
    );

    let p_parts = crate::systems::controls::control_part_boxes(state.view(), p, &rect, &rect, 1.0);
    assert_eq!(p_parts.len(), 1, "display: none hides the fill");
    assert_close(p_parts[0].style.background_color.r, 1.0, "progress track red");
    assert_close(p_parts[0].layout.width, 100.0, "the track spans the bar");
}

#[test]
fn base_range_input_lays_out_centered_track_fill_thumb_and_rtl_direction() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 200px; height: 100px; display: flex; }
        #base { appearance: base; width: 100px; height: 22px; }
        #rtl { appearance: base; direction: rtl; width: 100px; height: 22px; }
        #rtl::slider-track { height: 4px; width: 80px; background-color: #222222; }
        #rtl::slider-fill { background-color: #00ff00; }
        #rtl::slider-thumb { width: 12px; height: 12px; background-color: #ffffff; }
    </style></head><body>
        <input id="base" type="range" min="0" max="100" value="25">
        <input id="rtl" type="range" min="0" max="100" value="25">
    </body></html>"#;

    let (world, entity) = input_canvas(html, 200, 100);
    let base = node_index(&world, entity, "#base");
    let rtl = node_index(&world, entity, "#rtl");
    let state = canvas(&world, entity);
    let rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 22.0,
    };

    let base_parts = crate::systems::controls::control_part_boxes(state.view(), base, &rect, &rect, 1.0);
    assert_eq!(base_parts.len(), 3, "base range paints default track, fill, and thumb");
    assert!(base_parts[0].layout.height < rect.height, "base track is thinner than box");
    // The 12px thumb's centre travels 6..94, so 25% puts it at 28 and the
    // fill runs to it.
    assert_close(base_parts[1].layout.width, 28.0, "base fill reaches the thumb's centre");
    assert_close(base_parts[2].layout.width, 12.0, "base thumb defaults to 12px");
    assert_close(base_parts[2].layout.x, 22.0, "base thumb stays inside the track");

    let rtl_parts = crate::systems::controls::control_part_boxes(state.view(), rtl, &rect, &rect, 1.0);
    assert_eq!(rtl_parts.len(), 3);
    assert_close(rtl_parts[0].layout.x, 10.0, "narrower track centres horizontally");
    assert_close(rtl_parts[0].layout.width, 80.0, "explicit track width is honoured");
    // On the 80px track the thumb's centre travels 16..84 from the right, so
    // 25% puts it at 67 and the fill runs from it to the track's end.
    assert_close(rtl_parts[1].layout.width, 23.0, "rtl fill reaches the thumb's centre");
    assert_close(rtl_parts[1].layout.x, 67.0, "rtl fill anchors to track end");
    assert_close(rtl_parts[2].layout.x, 61.0, "rtl thumb centres 25% along its travel from the end");
}

#[test]
fn checkbox_and_radio_style_checkmark_and_indeterminate_across_appearances() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 300px; height: 100px; display: flex; }
        input { width: 16px; height: 16px; }
        #base-chk { appearance: base; background-color: #2f6fed; color: #ffffff; }
        #ind-chk { appearance: base; background-color: #2f6fed; color: #ffffff; }
        #box-chk { appearance: none; background-color: #13141a; }
        #box-chk:checked::checkmark { width: 6px; height: 6px; border-radius: 2px; background-color: #00ff00; }
        #hidden-chk { appearance: base; }
        #hidden-chk::checkmark { content: none; }
        #rad-on { appearance: base; background-color: #2f6fed; color: #ffffff; }
        #rad-off { appearance: base; }
    </style></head><body>
        <input id="base-chk" type="checkbox" checked>
        <input id="ind-chk" type="checkbox" checked="mixed">
        <input id="box-chk" type="checkbox" checked>
        <input id="hidden-chk" type="checkbox" checked>
        <input id="rad-on" type="radio" name="g" checked>
        <input id="rad-off" type="radio" name="g">
    </body></html>"#;

    let (world, entity) = input_canvas(html, 300, 100);
    let state = canvas(&world, entity);
    let rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 16.0,
        height: 16.0,
    };
    let text_input = || crate::systems::controls::TextInputPaintState {
        shaped: None,
        display_shaped: None,
        text: "",
        focused: false,
        caret: 0,
        caret_shown: false,
        selection: 0..0,
        composition_range: None,
        clip: None,
    };

    let base_chk = node_index(&world, entity, "#base-chk");
    let mut base_geo = crate::geometry_cache::NodeGeometry::default();
    crate::systems::controls::append_control_parts(
        &mut base_geo,
        state.view(),
        base_chk,
        &rect,
        &rect,
        text_input(),
        1.0,
    );
    assert!(
        base_geo.control_rects.len() > 2,
        "base checked checkbox draws tick strokes"
    );

    let ind_chk = node_index(&world, entity, "#ind-chk");
    let mut ind_geo = crate::geometry_cache::NodeGeometry::default();
    crate::systems::controls::append_control_parts(
        &mut ind_geo,
        state.view(),
        ind_chk,
        &rect,
        &rect,
        text_input(),
        1.0,
    );
    assert_eq!(ind_geo.control_rects.len(), 1, "indeterminate checkbox draws a dash");
    assert!(ind_geo.control_rects[0].size[0] > ind_geo.control_rects[0].size[1]);

    let box_chk = node_index(&world, entity, "#box-chk");
    let box_parts = crate::systems::controls::control_part_boxes(state.view(), box_chk, &rect, &rect, 1.0);
    assert_eq!(box_parts.len(), 1, "box-styled ::checkmark emits a part box");
    assert_close(box_parts[0].layout.width, 6.0, "checkmark width");
    assert_close(box_parts[0].layout.x, 5.0, "checkmark centered horizontally");
    assert_close(box_parts[0].style.background_color.g, 1.0, "checkmark green");

    let hidden_chk = node_index(&world, entity, "#hidden-chk");
    let mut hidden_geo = crate::geometry_cache::NodeGeometry::default();
    crate::systems::controls::append_control_parts(
        &mut hidden_geo,
        state.view(),
        hidden_chk,
        &rect,
        &rect,
        text_input(),
        1.0,
    );
    assert!(hidden_geo.control_rects.is_empty());
    assert!(crate::systems::controls::control_part_boxes(state.view(), hidden_chk, &rect, &rect, 1.0).is_empty());

    let rad_on = node_index(&world, entity, "#rad-on");
    let rad_parts = crate::systems::controls::control_part_boxes(state.view(), rad_on, &rect, &rect, 1.0);
    assert_eq!(rad_parts.len(), 1, "checked radio emits circular dot part");
    assert_eq!(
        rad_parts[0].style.border_radius.top_left,
        acacia_ui_style::LengthPercentage::Percent(50.0)
    );
    assert_close(rad_parts[0].style.background_color.r, 1.0, "base radio uses owner color");

    let rad_off = node_index(&world, entity, "#rad-off");
    assert!(
        crate::systems::controls::control_part_boxes(state.view(), rad_off, &rect, &rect, 1.0).is_empty(),
        "unchecked radio emits no dot"
    );
}

#[test]
fn progress_parts_respect_appearance_rtl_and_indeterminate_state() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 200px; height: 100px; display: flex; }
        progress { width: 100px; height: 10px; }
        #base { appearance: base; }
        #none { appearance: none; }
        #rtl { direction: rtl; }
        #rtl::slider-track { height: 6px; background-color: #222222; }
        #rtl::slider-fill { background-color: #00ff00; }
        #ind:indeterminate::slider-fill { width: 30%; background-color: #0000ff; }
    </style></head><body>
        <progress id="base" max="100" value="40"></progress>
        <progress id="none" max="100" value="40"></progress>
        <progress id="rtl" max="100" value="25"></progress>
        <progress id="ind" max="100"></progress>
    </body></html>"#;

    let (world, entity) = input_canvas(html, 200, 100);
    let state = canvas(&world, entity);
    let rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 10.0,
    };

    let base = node_index(&world, entity, "#base");
    let base_parts = crate::systems::controls::control_part_boxes(state.view(), base, &rect, &rect, 1.0);
    assert_eq!(base_parts.len(), 2, "base progress paints default track and fill");
    assert_close(base_parts[1].layout.width, 40.0, "determinate fill width");

    let none = node_index(&world, entity, "#none");
    let none_parts = crate::systems::controls::control_part_boxes(state.view(), none, &rect, &rect, 1.0);
    assert!(none_parts.is_empty(), "appearance: none without parts paints nothing");

    let rtl = node_index(&world, entity, "#rtl");
    let rtl_parts = crate::systems::controls::control_part_boxes(state.view(), rtl, &rect, &rect, 1.0);
    assert_eq!(rtl_parts.len(), 2);
    assert_close(rtl_parts[0].layout.height, 6.0, "track height");
    assert_close(rtl_parts[0].layout.y, 2.0, "track vertically centered");
    assert_close(rtl_parts[1].layout.width, 25.0, "rtl fill width");
    assert_close(rtl_parts[1].layout.x, 75.0, "rtl fill anchors on right edge");

    let ind = node_index(&world, entity, "#ind");
    assert!(state.view().is_indeterminate(ind));
    let ind_parts = crate::systems::controls::control_part_boxes(state.view(), ind, &rect, &rect, 1.0);
    assert_eq!(ind_parts.len(), 1, "indeterminate progress emits styled fill");
    assert_close(ind_parts[0].layout.width, 30.0, "explicit indeterminate width honoured");
    assert_close(ind_parts[0].style.background_color.b, 1.0, ":indeterminate rule applied");
    assert_close(ind_parts[0].opacity, 1.0, "explicit width keeps full opacity");
}
