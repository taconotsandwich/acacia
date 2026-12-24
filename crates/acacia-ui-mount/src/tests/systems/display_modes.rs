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
    let rect_of = |world: &World, state: &crate::mounted::MountedUIInstance, idx| {
        let views = UIWorldViews::new(world);
        let r = crate::systems::coordinates::absolute_layout_rect(
            views.tree(state),
            &state.layout_tree,
            &state.inline_layout,
            idx,
        )
        .unwrap();
        [r.x, r.y, r.width, r.height]
    };

    {
        let state = canvas(&world, entity);
        assert_rect(rect_of(&world, &state, a), [0.0, 0.0, 100.0, 20.0]);
        assert_rect(rect_of(&world, &state, b), [100.0, 0.0, 100.0, 20.0]);
        assert_rect(rect_of(&world, &state, ga), [0.0, 40.0, 100.0, 20.0]);
        assert_rect(rect_of(&world, &state, gb), [100.0, 40.0, 100.0, 20.0]);
        assert_rect(rect_of(&world, &state, wrap), [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(hit_test_canvas_at(&world, &state, [50.0, 10.0]), Some(a));
        assert_eq!(hit_test_canvas_at(&world, &state, [150.0, 10.0]), Some(b));
    }

    // Dynamically switch `#wrap` from `contents` to `block`: `#wrap` becomes a
    // single flex item holding stacked block children `#a` and `#b`.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, wrap, "as-block", true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert_rect(rect_of(&world, &state, a), [0.0, 0.0, 0.0, 20.0]);
        assert_rect(rect_of(&world, &state, b), [0.0, 20.0, 0.0, 20.0]);
    }

    // Switch back to `contents`: `#a` and `#b` unbox directly into `#flex` again.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, wrap, "as-block", false));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert_rect(rect_of(&world, &state, a), [0.0, 0.0, 100.0, 20.0]);
        assert_rect(rect_of(&world, &state, b), [100.0, 0.0, 100.0, 20.0]);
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
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);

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
        crate::systems::controls::append_control_parts(&mut geo, view, idx, &rect, &rect, input, 1.0);
        geo
    };

    let t_geo = paint_parts(t);
    assert_close(t_geo.control_rects[0].color[0], 1.0, "toggle accent red");
    assert_close(t_geo.control_rects[0].color[1], 0.0, "toggle accent green");

    let s_parts = crate::systems::controls::control_part_boxes(
        view,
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
    assert_close(s_parts[1].style.background_color.g, 1.0, "slider accent green");

    let p_parts = crate::systems::controls::control_part_boxes(
        view,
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

/// A tall slider is a thin groove with a round thumb of the usual size, not a
/// bar that fills its box.
#[test]
fn a_slider_keeps_its_groove_and_thumb_at_any_height() {
    use acacia_ui_style::{Corners, LengthPercentage};

    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 300px; height: 100px; display: flex; }
        input { width: 100px; }
        #own { background-color: #101010; }
        #image { background-image: linear-gradient(to right, #101010, #202020); }
    </style></head><body>
        <input id="s" type="range" min="0" max="100" value="50">
        <input id="own" type="range" min="0" max="100" value="50">
        <input id="image" type="range" min="0" max="100" value="50">
    </body></html>"#;
    let (world, entity) = input_canvas(html, 300, 100);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let parts = |id: &str, height: f32| {
        let rect = acacia_core::Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height,
        };
        let slider = node_index(&world, entity, id);
        crate::systems::controls::control_part_boxes(views.tree(&state), slider, &rect, &rect, 1.0)
    };
    let boxes = |id: &str, height: f32| {
        let parts = parts(id, height);
        parts
            .iter()
            .map(|part| [part.layout.x, part.layout.y, part.layout.width, part.layout.height])
            .collect::<Vec<_>>()
    };

    for (height, groove) in [(2.0, 2.0), (4.0, 4.0), (5.0, 4.0), (16.0, 4.0), (22.0, 4.0), (44.0, 4.0)] {
        let middle = 20.0 + height / 2.0;
        let fill_and_thumb = [
            [10.0, middle - groove / 2.0, 50.0, groove],
            [54.0, middle - 6.0, 12.0, 12.0],
        ];
        let all = [&[[10.0, middle - groove / 2.0, 100.0, groove]][..], &fill_and_thumb].concat();
        assert_eq!(boxes("#s", height), all, "{height}px");
        // The background of an input as thin as a groove is its groove.
        let own = if height <= 4.0 { &fill_and_thumb[..] } else { &all };
        for id in ["#own", "#image"] {
            assert_eq!(boxes(id, height), own, "{id} at {height}px");
        }
        let radii = parts("#s", height).into_iter().map(|part| part.style.border_radius);
        assert_eq!(
            radii.collect::<Vec<_>>(),
            [
                Corners::all(LengthPercentage::Px(groove / 2.0)),
                Corners::all(LengthPercentage::Px(groove / 2.0)),
                Corners::all(LengthPercentage::Percent(50.0)),
            ],
            "{height}px"
        );
    }
}

#[test]
fn slider_checkbox_radio_and_progress_parts_respect_appearance_rtl_and_state() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 300px; height: 100px; display: flex; }
        input[type="range"], progress { width: 100px; height: 10px; }
        input[type="checkbox"], input[type="radio"] { width: 16px; height: 16px; }
        #none-rng, #none-prg { appearance: none; }
        #rtl-rng, #rtl-prg { direction: rtl; }
    </style></head><body>
        <input id="s" type="range" min="0" max="100" value="50">
        <input id="none-rng" type="range" min="0" max="100" value="50">
        <input id="rtl-rng" type="range" min="0" max="100" value="25">
        <input id="ind-chk" type="checkbox" checked="mixed">
        <input id="rad-on" type="radio" name="g" checked>
        <input id="rad-off" type="radio" name="g">
        <progress id="prg" max="100" value="40"></progress>
        <progress id="none-prg" max="100" value="40"></progress>
        <progress id="rtl-prg" max="100" value="25"></progress>
        <progress id="ind-prg" max="100"></progress>
    </body></html>"#;

    let (world, entity) = input_canvas(html, 300, 100);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 10.0,
    };

    let s = node_index(&world, entity, "#s");
    let slider = crate::systems::controls::control_part_boxes(view, s, &rect, &rect, 1.0);
    assert_eq!(slider.len(), 3, "auto range paints groove, fill and thumb");
    assert_close(slider[0].layout.width, 100.0, "range groove width");
    assert_close(slider[1].layout.width, 50.0, "range fill width");
    assert_close(slider[2].layout.width, 12.0, "range thumb width");

    let none_rng = node_index(&world, entity, "#none-rng");
    assert!(crate::systems::controls::control_part_boxes(view, none_rng, &rect, &rect, 1.0).is_empty());

    let rtl_rng = node_index(&world, entity, "#rtl-rng");
    let rtl_parts = crate::systems::controls::control_part_boxes(view, rtl_rng, &rect, &rect, 1.0);
    assert_eq!(rtl_parts.len(), 3);
    assert!(rtl_parts[1].layout.x > 50.0, "rtl fill anchors on right edge");

    let chk_rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 16.0,
        height: 16.0,
    };
    let ind_chk = node_index(&world, entity, "#ind-chk");
    let mut ind_geo = crate::geometry_cache::NodeGeometry::default();
    crate::systems::controls::append_control_parts(
        &mut ind_geo,
        view,
        ind_chk,
        &chk_rect,
        &chk_rect,
        crate::systems::controls::TextInputPaintState {
            shaped: None,
            display_shaped: None,
            text: "",
            focused: false,
            caret: 0,
            caret_shown: false,
            selection: 0..0,
            composition_range: None,
            clip: None,
        },
        1.0,
    );
    assert_eq!(ind_geo.control_rects.len(), 1, "indeterminate checkbox draws a dash");
    assert!(ind_geo.control_rects[0].size[0] > ind_geo.control_rects[0].size[1]);

    let rad_on = node_index(&world, entity, "#rad-on");
    let rad_parts = crate::systems::controls::control_part_boxes(view, rad_on, &chk_rect, &chk_rect, 1.0);
    assert_eq!(rad_parts.len(), 1, "checked radio emits circular dot part");
    assert_eq!(
        rad_parts[0].style.border_radius.top_left,
        acacia_ui_style::LengthPercentage::Percent(50.0)
    );

    let rad_off = node_index(&world, entity, "#rad-off");
    assert!(crate::systems::controls::control_part_boxes(view, rad_off, &chk_rect, &chk_rect, 1.0).is_empty());

    let prg = node_index(&world, entity, "#prg");
    let prg_parts = crate::systems::controls::control_part_boxes(view, prg, &rect, &rect, 1.0);
    assert_eq!(prg_parts.len(), 1, "auto progress paints fill");
    assert_close(prg_parts[0].layout.width, 40.0, "determinate fill width");

    let none_prg = node_index(&world, entity, "#none-prg");
    assert!(crate::systems::controls::control_part_boxes(view, none_prg, &rect, &rect, 1.0).is_empty());

    let rtl_prg = node_index(&world, entity, "#rtl-prg");
    let rtl_prg_parts = crate::systems::controls::control_part_boxes(view, rtl_prg, &rect, &rect, 1.0);
    assert_close(rtl_prg_parts[0].layout.width, 25.0, "rtl progress fill width");
    assert_close(rtl_prg_parts[0].layout.x, 75.0, "rtl progress fill anchors on right edge");

    let ind_prg = node_index(&world, entity, "#ind-prg");
    assert!(view.is_indeterminate(ind_prg));
    let ind_prg_parts = crate::systems::controls::control_part_boxes(view, ind_prg, &rect, &rect, 1.0);
    assert_eq!(ind_prg_parts.len(), 1, "indeterminate progress emits fill");
}
