


#[test]
fn a_named_move_takes_the_place_an_element_named_and_skips_what_was_written_out() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let one = node_index(&world, canvas, "#one");
    let three = node_index(&world, canvas, "#three");
    let promoted = node_index(&world, canvas, "#promoted");
    let skipped = node_index(&world, canvas, "#skipped");

    let walked = walk_by_name(
        &mut world,
        canvas,
        &[acacia_ui_api::UIFocusDirection::Next; 4],
    );
    assert_eq!(
        walked,
        vec![Some(promoted), Some(one), Some(three), Some(promoted)],
        "the element naming a place should come first however late it was written, \
         and the walk should wrap"
    );
    assert!(
        !walked.contains(&Some(skipped)),
        "a named move should never land on an element written out of the walk"
    );
}

#[test]
fn a_named_move_stays_inside_an_open_dialog() {
    let (mut world, canvas) = navigation_world(MODAL_TABS);
    let page = node_index(&world, canvas, "#page");
    let cancel = node_index(&world, canvas, "#cancel");
    let ok = node_index(&world, canvas, "#ok");

    assert_eq!(
        focused(&world, canvas),
        None,
        "nothing has been routed yet, so the walk starts from nowhere"
    );
    let walked = walk_by_name(
        &mut world,
        canvas,
        &[acacia_ui_api::UIFocusDirection::Next; 3],
    );
    assert_eq!(
        walked,
        vec![Some(cancel), Some(ok), Some(cancel)],
        "a named move should enter the walk at the dialog's start rather than the \
         document's, and off its end should come back there"
    );
    assert!(
        !walked.contains(&Some(page)),
        "a named move should no more leave an open dialog than a key does"
    );
}

#[test]
fn a_named_move_with_one_element_to_reach_is_no_move_at_all() {
    let (mut world, canvas) = navigation_world(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#only { width: 50px; height: 40px; }
</style></head><body><div id="only" tabindex="0"></div><div id="plain"></div></body></html>"#,
    );
    let only = node_index(&world, canvas, "#only");

    assert!(
        move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Next).is_some(),
        "the first move should enter the walk"
    );
    assert_eq!(focused(&world, canvas), Some(only));

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    assert_eq!(
        move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Next),
        None,
        "wrapping onto the element that already holds focus is not a move"
    );
    assert!(
        focus_kinds(&world).is_empty(),
        "a move that did not happen publishes nothing"
    );
}

#[test]
fn css_nav_targets_override_all_four_directions_in_mount() {
    let (mut world, canvas) = navigation_world(
        r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; display: flex; }
div { width: 40px; height: 40px; }
#a { nav-right: #d; nav-down: #c; }
#d { nav-left: #a; nav-up: #b; }
</style></head><body>
<div id="a" tabindex="0"></div>
<div id="b" tabindex="0"></div>
<div id="c" tabindex="0"></div>
<div id="d" tabindex="0"></div>
</body></html>"##,
    );
    let a = node_index(&world, canvas, "#a");
    let b = node_index(&world, canvas, "#b");
    let c = node_index(&world, canvas, "#c");
    let d = node_index(&world, canvas, "#d");

    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Next).is_some());
    assert_eq!(focused(&world, canvas), Some(a));

    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Right).is_some());
    assert_eq!(focused(&world, canvas), Some(d));

    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Left).is_some());
    assert_eq!(focused(&world, canvas), Some(a));

    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Down).is_some());
    assert_eq!(focused(&world, canvas), Some(c));

    // Jump back to #d via sequential moves, then check nav-up: #b.
    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Next).is_some());
    assert_eq!(focused(&world, canvas), Some(d));
    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Up).is_some());
    assert_eq!(focused(&world, canvas), Some(b));
}

#[test]
fn acacia_focusable_false_excludes_focus_and_true_does_not_grant_it() {
    let doc = r#"<!DOCTYPE html><html><body>
<div id="yes" tabindex="0"></div>
<div id="only_true" acacia-focusable="true"></div>
<button id="disabled_by_attr" acacia-focusable="false">Off</button>
<div id="tab_and_off" tabindex="0" acacia-focusable="false">No</div>
</body></html>"#;
    let (world, canvas) = navigation_world(doc);
    let yes = node_index(&world, canvas, "#yes");
    let only_true = node_index(&world, canvas, "#only_true");
    let disabled_by_attr = node_index(&world, canvas, "#disabled_by_attr");
    let tab_and_off = node_index(&world, canvas, "#tab_and_off");

    let store = world.resource::<crate::UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);

    assert!(crate::systems::focus::is_focusable(view, yes));
    assert!(!crate::systems::focus::is_focusable(view, only_true));
    assert!(!crate::systems::focus::is_focusable(view, disabled_by_attr));
    assert!(!crate::systems::focus::is_focusable(view, tab_and_off));
    assert!(crate::systems::focus::written_unfocusable(view, disabled_by_attr));
    assert!(!crate::systems::focus::written_unfocusable(view, only_true));
    assert!(!crate::systems::focus::written_unfocusable(view, yes));
    assert!(!crate::systems::focus::written_unfocusable(view, Entity::PLACEHOLDER));
}

#[test]
fn sortable_header_and_item_key_parent_rules_gate_focusability() {
    let doc = r#"<!DOCTYPE html><html><head>
<template name="row"><div id="item_outside" acacia-item-key="$key"></div></template>
</head><body>
<table><thead><tr><th id="th_sort" acacia-sortable="true">Name</th><th id="th_plain">Plain</th></tr></thead></table>
<div id="div_sort" acacia-sortable="true"></div>
<div id="plain_parent" acacia-items="rows" acacia-item-template="row"></div>
</body></html>"#;
    let (mut world, canvas) = navigation_world(doc);
    let th_sort = node_index(&world, canvas, "#th_sort");
    let th_plain = node_index(&world, canvas, "#th_plain");
    let div_sort = node_index(&world, canvas, "#div_sort");
    let item_outside = crate::test_support::systems::with_canvas_mut(&mut world, canvas, |world, state| {
        crate::replace_presentation_collection(
            world,
            state,
            acacia_ui_api::UICollectionId::from_name("rows"),
            vec![crate::UICollectionRecord::new(
                crate::UISelectionKey::Integer(1),
                Vec::new(),
            )],
        )
        .unwrap();
        let list = state.element_handle(world, "plain_parent").unwrap();
        let item = state
            .collection_item_handle(world, list, &crate::UISelectionKey::Integer(1), "item_outside")
            .unwrap();
        state.resolve(world, item).unwrap()
    });

    let store = world.resource::<crate::UIDocumentStore>();
    let views = UIWorldViews::new(&world);
    let view = views.tree(store.get(canvas).unwrap());
    assert!(crate::systems::focus::is_focusable(view, th_sort));
    assert!(!crate::systems::focus::is_focusable(view, th_plain));
    assert!(!crate::systems::focus::is_focusable(view, div_sort));
    assert!(!crate::systems::focus::is_focusable(view, item_outside));
}

/// HTML §6.6.3: an `a` with an `href` is a link and takes focus; an `a`
/// without one is a plain element and does not, nor does an `href` on
/// anything but an `a`.
#[test]
fn a_link_takes_focus_and_an_anchor_without_an_href_does_not() {
    let doc = r#"<!DOCTYPE html><html><body>
<a id="link" href="next.html">Next</a>
<a id="empty" href="">Here</a>
<a id="plain">Plain</a>
<div id="div" href="next.html">Div</div>
</body></html>"#;
    let (world, canvas) = navigation_world(doc);
    let store = world.resource::<crate::UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    for (selector, link) in [("#link", true), ("#empty", true), ("#plain", false), ("#div", false)] {
        let node = node_index(&world, canvas, selector);
        assert_eq!(crate::systems::controls::is_link(view, node), link, "{selector}");
        assert_eq!(crate::systems::focus::is_focusable(view, node), link, "{selector}");
    }
}

#[test]
fn spatial_left_ignores_elements_to_the_right() {
    let (mut world, canvas) = navigation_world(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; position: relative; width: 200px; height: 100px; }
#left { position: absolute; left: 20px; top: 0; width: 40px; height: 20px; }
#right { position: absolute; left: 80px; top: 0; width: 40px; height: 20px; }
</style></head><body><div id="left" tabindex="0"></div><div id="right" tabindex="0"></div></body></html>"#,
    );
    let left = node_index(&world, canvas, "#left");
    let right = node_index(&world, canvas, "#right");

    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Next).is_some());
    assert_eq!(focused(&world, canvas), Some(left));
    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Left).is_none());
    assert_eq!(focused(&world, canvas), Some(left));

    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Right).is_some());
    assert_eq!(focused(&world, canvas), Some(right));
    assert!(move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Left).is_some());
    assert_eq!(focused(&world, canvas), Some(left));
}
