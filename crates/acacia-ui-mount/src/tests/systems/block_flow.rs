#[test]
fn mixed_block_and_inline_children_split_into_anonymous_block_runs() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
        #p { width: 240px; font-size: 14px; line-height: 20px; }
        #mid { display: block; height: 30px; margin: 10px 0; }
        #mid.as-inline { display: inline; }
    </style></head><body>
        <div id="p">First <span id="a">alpha</span><div id="mid"></div>Second <span id="b">beta</span></div>
    </body></html>"#;

    let (mut world, entity) = input_canvas(html, 300, 200);
    let p = node_index(&world, entity, "#p");
    let a = node_index(&world, entity, "#a");
    let mid = node_index(&world, entity, "#mid");
    let b = node_index(&world, entity, "#b");
    let rect_of = |world: &World, state: &crate::mounted::MountedUIInstance, idx| {
        let views = UIWorldViews::new(world);
        crate::systems::coordinates::absolute_layout_rect(
            views.tree(state),
            &state.layout_tree,
            &state.inline_layout,
            idx,
        )
        .unwrap()
    };

    {
        let state = canvas(&world, entity);
        assert!(state.inline_layout.contexts.contains_key(&p));
        let split = state.inline_layout.splits.get(&p).expect("mixed block split");
        assert_eq!(split.run_children.len(), 2);
        let ra = rect_of(&world, &state, a);
        let rm = rect_of(&world, &state, mid);
        let rb = rect_of(&world, &state, b);
        assert!(rm.y() >= ra.y() + ra.height() + 9.0, "a={ra:?} mid={rm:?}");
        assert!(rb.y() >= rm.y() + rm.height() + 9.0, "mid={rm:?} b={rb:?}");
    }

    // Changing `#mid` to `inline` collapses `#p` back into a single continuous inline context.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, mid, "as-inline", true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert!(!state.inline_layout.splits.contains_key(&p));
        let ra = rect_of(&world, &state, a);
        let rb = rect_of(&world, &state, b);
        assert_close(ra.y(), rb.y(), "inline runs re-merged onto same line");
    }

    // Switching `#mid` back to `block` splits `#p` again.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, mid, "as-inline", false));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert_eq!(state.inline_layout.splits.get(&p).unwrap().run_children.len(), 2);
        let ra = rect_of(&world, &state, a);
        let rm = rect_of(&world, &state, mid);
        let rb = rect_of(&world, &state, b);
        assert!(rm.y() >= ra.y() + ra.height() + 9.0, "re-split a={ra:?} mid={rm:?}");
        assert!(rb.y() >= rm.y() + rm.height() + 9.0, "re-split mid={rm:?} b={rb:?}");
    }
}

#[test]
fn out_of_flow_element_and_floats_interact_cleanly_with_inline_runs() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
        #oof-host { position: relative; width: 300px; font-size: 14px; line-height: 20px; }
        #abs { position: absolute; left: 5px; top: 5px; width: 10px; height: 10px; }
        #float-host { width: 220px; font-size: 14px; line-height: 20px; }
        #flt { float: left; width: 60px; height: 40px; }
        #cleared { clear: left; height: 20px; }
    </style></head><body>
        <div id="oof-host"><span id="lead">One</span><div id="abs"></div><span id="tail">Two</span></div>
        <div id="float-host"><div id="flt"></div><span id="beside">Beside</span><div id="cleared"></div></div>
    </body></html>"#;

    let (world, entity) = input_canvas(html, 400, 300);
    let oof_host = node_index(&world, entity, "#oof-host");
    let lead = node_index(&world, entity, "#lead");
    let tail = node_index(&world, entity, "#tail");
    let flt = node_index(&world, entity, "#flt");
    let beside = node_index(&world, entity, "#beside");
    let cleared = node_index(&world, entity, "#cleared");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let rect_of = |idx| {
        crate::systems::coordinates::absolute_layout_rect(view, &state.layout_tree, &state.inline_layout, idx).unwrap()
    };

    assert!(!state.inline_layout.splits.contains_key(&oof_host));
    let r_lead = rect_of(lead);
    let r_tail = rect_of(tail);
    assert_close(r_lead.y(), r_tail.y(), "out-of-flow child does not split inline flow");
    assert!(r_tail.x() > r_lead.x());

    let r_flt = rect_of(flt);
    let r_beside = rect_of(beside);
    let r_cleared = rect_of(cleared);
    assert_close(r_flt.width(), 60.0, "float width");
    assert!(r_beside.x() >= 60.0 - 0.5, "inline run avoids float: beside={r_beside:?}");
    assert!(r_beside.y() < r_flt.y() + r_flt.height(), "beside shares row with float");
    assert!(r_cleared.y() >= r_flt.y() + r_flt.height() - 0.5, "cleared moves below float");
}

#[test]
fn css21_9_5_only_the_lines_beside_a_float_are_shortened() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        #host { width: 200px; font-size: 14px; line-height: 20px; }
        #flt { float: left; width: 60px; height: 30px; }
    </style></head><body>
        <div id="host"><div id="flt"></div><span id="text">one two three four five six seven eight
            nine ten eleven twelve thirteen fourteen fifteen sixteen</span></div>
    </body></html>"#;

    let (world, entity) = input_canvas(html, 400, 300);
    let host = node_index(&world, entity, "#host");
    let text = node_index(&world, entity, "#text");
    let state = canvas(&world, entity);
    let host_x = state.layout_rect(&world, host).unwrap().x();
    let lines = state.inline_layout.fragments(text);
    assert!(lines.len() >= 4, "the text wraps onto at least four lines: {lines:?}");
    // The float is 30px tall: it reaches the first line (0..20) and the
    // second (20..40), and no line after them.
    for line in &lines[..2] {
        assert!(line.x() - host_x >= 60.0 - 0.5, "a line beside the float starts past it: {lines:?}");
        assert!(line.x() - host_x + line.width() <= 200.5, "and ends inside the host: {lines:?}");
    }
    for line in &lines[2..] {
        assert!(line.x() - host_x <= 0.5, "a line below the float starts at the host's edge: {lines:?}");
    }
    assert!(
        lines[2].width() > 140.5,
        "a line below the float is broken at the host's full width: {lines:?}"
    );
}
