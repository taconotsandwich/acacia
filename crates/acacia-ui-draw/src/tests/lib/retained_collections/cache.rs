use super::*;

#[test]
fn chart_layout_keeps_unchanged_installed_shapes_and_atlas_placement() {
    let (mut world, entity) = fixture(600);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    let text = {
        let state = canvas(&world, entity);
        state.view().children(state.view().children(hierarchy)[0])[0]
    };
    let (lines, atlas) = {
        let state = canvas(&world, entity);
        (
            state.shaped_text[&text].lines.as_ptr(),
            state.shaped_text_atlas_keys[&text].clone(),
        )
    };
    replace_oldest(&mut world, entity, 0, 600);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let state = canvas(&world, entity);
    assert_eq!(
        state.shaped_text[&text].lines.as_ptr(),
        lines,
        "a cache hit must keep the installed shape, not clone and replace it"
    );
    assert_eq!(
        state.shaped_text_atlas_keys.get(&text),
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
    for node in [hierarchy, inspector] {
        assert!(
            state.geometry_cache.get(node).is_some(),
            "unchanged geometry for {node} survives layout"
        );
        assert!(
            !state.nodes[node as usize]
                .dirty
                .contains(DirtyFlags::PAINT_DIRTY)
        );
    }
}

#[test]
fn recycled_text_with_identical_final_inputs_keeps_its_shape() {
    let markup = MARKUP
        .replace(
            "data-item-key=\"$key\"",
            "data-item-key=\"$key\" data-bind-text=\"$item.label\"",
        )
        .replace(
            ".bar { flex-shrink:0; width:1px;",
            ".bar { flex-shrink:0; width:180px;",
        );
    let label = acacia_ui_api::UiCollectionFieldId::from_name("label");
    let record = |value| {
        UiCollectionRecord::new(
            key(value),
            vec![(
                label,
                acacia_ui_mount::UiBindingValue::Text("same label".into()),
            )],
        )
    };
    let (mut world, entity) = fixture_with(&markup, 0);
    acacia_ui_mount::replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![record(0), record(1)],
    )
    .unwrap();
    settle(&mut world);
    let old = item(&canvas(&world, entity), 0);
    let node = canvas(&world, entity).resolve(old).unwrap();
    assert!(canvas(&world, entity).shaped_text.contains_key(&node));
    take();
    acacia_ui_mount::replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![record(1), record(2)],
    )
    .unwrap();
    settle(&mut world);
    assert_eq!(
        canvas(&world, entity).resolve(old),
        Err(acacia_ui_mount::UiHandleRefusal::Stale)
    );
    assert_eq!(
        canvas(&world, entity)
            .resolve(item(&canvas(&world, entity), 2))
            .unwrap(),
        node
    );
    let shapes = take()
        .into_iter()
        .filter(|work| matches!(work, Work::Shape(_)))
        .count();
    assert_eq!(
        shapes, 0,
        "reset and rebinding are not new final text/font/width inputs"
    );
}

#[test]
fn reinstalling_outer_lines_keeps_an_embedded_contexts_independent_shape() {
    let markup = r#"<html><head><style>
    html,body { margin:0; width:100%; height:100%; }
    #outer { width:500px; } #outer.narrow { width:400px; }
    #chart { width:180px; height:24px; }
    </style><ui-template name="bar"><div id="bar" data-item-key="$key"></div></ui-template></head>
    <body><div id="outer">before <div id="chart" data-items="frames" data-item-template="bar"></div> after</div></body></html>"#;
    let (mut world, entity) = fixture_with(markup, 0);
    let nested = node_index(&world, entity, "#chart");
    let handle = canvas(&world, entity).element_handle("chart").unwrap();
    acacia_ui_mount::set_presentation_text(state_mut(&mut world, entity), handle, "nested")
        .unwrap();
    settle(&mut world);
    assert!(canvas(&world, entity).shaped_text.contains_key(&nested));
    let outer = node_index(&world, entity, "#outer");
    state_mut(&mut world, entity).write_class_at(outer, "narrow", true);
    settle(&mut world);
    assert!(
        canvas(&world, entity).shaped_text.contains_key(&nested),
        "outer inline-box geometry does not own the embedded context's text"
    );
}

#[test]
fn viewport_invalidation_keeps_unchanged_geometry_available_for_replay() {
    let (mut world, entity) = fixture(3);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    acacia_ui_mount::systems::canvas_sync::mark_canvas_layout_dirty(state_mut(&mut world, entity));
    ui_layout_system(&mut world);
    assert!(
        canvas(&world, entity)
            .geometry_cache
            .get(hierarchy)
            .is_some(),
        "unchanged geometry must not disappear between layout and paint"
    );
}
