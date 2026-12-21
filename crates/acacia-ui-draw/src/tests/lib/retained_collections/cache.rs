use super::*;
#[test]
fn chart_layout_keeps_unchanged_installed_shapes_and_atlas_placement() {
    let (mut world, entity) = fixture(600);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    let text = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        tree.children(tree.children(hierarchy)[0])[0]
    };
    let (lines, atlas) = {
        let state = canvas(&world, entity);
        (
            state.shaped_text(&world, text).unwrap().lines.as_ptr(),
            state.shaped_text_atlas_key(&world, text).unwrap().clone(),
        )
    };
    replace_oldest(&mut world, entity, 0, 600);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let state = canvas(&world, entity);
    assert_eq!(
        state.shaped_text(&world, text).unwrap().lines.as_ptr(),
        lines,
        "a cache hit must keep the installed shape, not clone and replace it"
    );
    assert_eq!(
        state.shaped_text_atlas_key(&world, text).as_deref(),
        Some(&atlas),
        "unchanged glyph placement remains resolved"
    );
}

#[test]
fn chart_layout_keeps_geometry_outside_its_changed_placement() {
    let (mut world, entity) = fixture(600);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    let inspector = node_index(&world, entity, "#inspector");
    for node in [hierarchy, inspector] {
        assert!(canvas(&world, entity).geometry_cache.get(node).is_some());
    }
    replace_oldest(&mut world, entity, 0, 600);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let tree = views.tree(&state);
    for node in [hierarchy, inspector] {
        assert!(
            state.geometry_cache.get(node).is_some(),
            "unchanged geometry for {node:?} survives layout"
        );
        assert!(!tree.dirty(node).contains(DirtyFlags::PAINT_DIRTY));
    }
}

#[test]
fn recycled_text_with_identical_final_inputs_keeps_its_shape() {
    let markup = MARKUP
        .replace(
            "acacia-item-key=\"$key\"",
            "acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\"",
        )
        .replace(".bar { flex-shrink:0; width:1px;", ".bar { flex-shrink:0; width:180px;");
    let label = acacia_ui_api::UICollectionFieldId::from_name("label");
    let record = |value| {
        UICollectionRecord::new(
            key(value),
            vec![(label, acacia_ui_mount::UIBindingValue::text("same label".into()))],
        )
    };
    let (mut world, entity) = fixture_with(&markup, 0);
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![record(0), record(1)])
            .unwrap();
    });
    settle(&mut world);
    let (old, old_node, kept, kept_node, kept_lines) = {
        let state = canvas(&world, entity);
        let old = item(&world, &state, 0);
        let old_node = state.resolve(&world, old).unwrap();
        let kept = item(&world, &state, 1);
        let kept_node = state.resolve(&world, kept).unwrap();
        assert!(state.shaped_text(&world, old_node).is_some());
        assert!(state.geometry_cache.get(old_node).is_some());
        let kept_lines = state.shaped_text(&world, kept_node).unwrap().lines.as_ptr();
        (old, old_node, kept, kept_node, kept_lines)
    };
    take();
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![record(1), record(2)])
            .unwrap();
    });
    settle(&mut world);
    let work = take();
    {
        let state = canvas(&world, entity);
        assert_eq!(state.resolve(&world, old), Err(acacia_ui_mount::UIHandleRefusal::Stale));
        assert!(!world.is_alive(old_node));
        assert!(
            state.geometry_cache.get(old_node).is_none(),
            "despawned row evicts cached geometry"
        );
        assert!(
            !state.measure_cache.keys().any(|k| k.entity == old_node),
            "despawned row evicts measure cache entries"
        );
        assert_eq!(state.resolve(&world, kept), Ok(kept_node));
        assert_eq!(
            state.shaped_text(&world, kept_node).unwrap().lines.as_ptr(),
            kept_lines,
            "surviving row keeps its installed shape"
        );
        let fresh = item(&world, &state, 2);
        let fresh_node = state.resolve(&world, fresh).unwrap();
        assert_ne!(fresh_node, old_node);
        assert!(state.shaped_text(&world, fresh_node).is_some());
        assert!(
            !work.contains(&Work::Shape(kept_node)),
            "unchanged surviving row must not be reshaped"
        );
    }
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![record(2), record(1)])
            .unwrap();
    });
    settle(&mut world);
    let shapes = take().into_iter().filter(|work| matches!(work, Work::Shape(_))).count();
    assert_eq!(
        shapes, 0,
        "reordering rows with identical final text/font/width inputs must not reshape"
    );
}

#[test]
fn reinstalling_outer_lines_keeps_an_embedded_contexts_independent_shape() {
    let markup = r#"<!DOCTYPE html><html><head><style>
    html,body { margin:0; width:100%; height:100%; }
    #outer { width:500px; } #outer.narrow { width:400px; }
    #chart { width:180px; height:24px; }
    </style><template name="bar"><div id="bar" acacia-item-key="$key"></div></template></head>
    <body><div id="outer">before <div id="chart" acacia-items="frames"
    acacia-item-template="bar"></div> after</div></body></html>"#;
    let (mut world, entity) = fixture_with(markup, 0);
    let nested = node_index(&world, entity, "#chart");
    with_canvas_mut(&mut world, entity, |world, state| {
        let handle = state.element_handle(world, "chart").unwrap();
        acacia_ui_mount::set_presentation_text(world, state, handle, "nested").unwrap();
    });
    settle(&mut world);
    assert!(canvas(&world, entity).shaped_text(&world, nested).is_some());
    let outer = node_index(&world, entity, "#outer");
    with_canvas_mut(&mut world, entity, |world, state| {
        state.write_class_slot(world, outer, "narrow", true);
    });
    settle(&mut world);
    assert!(
        canvas(&world, entity).shaped_text(&world, nested).is_some(),
        "outer inline-box geometry does not own the embedded context's text"
    );
}

#[test]
fn viewport_invalidation_keeps_unchanged_geometry_available_for_replay() {
    let (mut world, entity) = fixture(3);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::systems::canvas_sync::mark_canvas_layout_dirty(world, state);
    });
    ui_layout_system(&mut world);
    assert!(
        canvas(&world, entity).geometry_cache.get(hierarchy).is_some(),
        "unchanged geometry must not disappear between layout and paint"
    );
}
