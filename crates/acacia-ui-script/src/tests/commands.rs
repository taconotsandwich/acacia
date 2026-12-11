// -----------------------------------------------------------------------
// The command pass: each queued command reaches the mount that owns it
// -----------------------------------------------------------------------

/// A writable text run, a text field, a select and a plain box.
const CONTROLS: &str = concat!(
    r#"<html><head><style>.kw { color: #00ff00; }</style></head><body>"#,
    r#"<label id="caption">old</label>"#,
    r#"<input id="field" type="text" value="let x"></input>"#,
    r#"<select id="pick"><option value="alpha">Alpha</option><option value="beta">Beta</option></select>"#,
    r#"<button id="go">Go</button>"#,
    r#"<div id="card"></div>"#,
    r#"</body></html>"#,
);

/// A list whose rows a script supplies.
const ROWS: &str = concat!(
    r#"<html><head>"#,
    r#"<template name="row"><div id="row" acacia-item-key="$key">"#,
    r#"<label id="label" acacia-bind-text="$item.label"></label></div></template>"#,
    r#"</head><body><div id="list" acacia-items="rows" acacia-item-template="row"></div></body></html>"#,
);

/// The property value one served read carries.
fn served_property(world: &World, command: UiCommandId) -> UiPropertyValueData {
    match served(world, command) {
        UiCommandResultValueData::Property(value) => value.data().expect("a value decodes"),
        other => panic!("expected a property value, got {other:?}"),
    }
}

/// The text `element` holds on `canvas`, read straight from the mount.
fn mounted_text(world: &World, canvas: Entity, element: UiElementId) -> String {
    let store = world.resource::<acacia_ui_mount::mounted::UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    acacia_ui_mount::presentation_text(state, element)
        .expect("the element holds text")
        .to_owned()
}

/// One row keyed `key` whose label reads `label`.
fn row(commands: &mut UiPresentationCommands, key: i64, label: &str) -> UiCollectionRecord {
    let value = commands.text_value(label);
    commands.record(
        UiCollectionKey::integer(key),
        &[UiCollectionFieldValue {
            field: UiCollectionFieldId::from_name("label"),
            value,
        }],
    )
}

#[test]
fn a_write_is_applied_before_the_read_behind_it_and_both_are_answered() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let (write, read) = queue(&mut world, |commands| {
        (commands.set_text(caption, "new"), commands.get_text(caption))
    });
    frame(&mut world);

    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    assert_eq!(served_text(&world, read), "new");
    assert_eq!(mounted_text(&world, canvas, caption), "new");
    assert!(
        world.resource::<UiPresentationCommands>().is_empty(),
        "the command pass takes what it applies"
    );
}

#[test]
fn a_text_selection_is_written_read_and_typed_over() {
    let (mut world, canvas) = world(CONTROLS);
    let field = element(&world, canvas, "field");

    let (selected, read, replaced, caret) = queue(&mut world, |commands| {
        (
            commands.set_text_selection(field, 1, 5),
            commands.get(field, UiPropertyId::TEXT_SELECTION),
            commands.try_replace_selection(field, "y"),
            commands.get(field, UiPropertyId::TEXT_SELECTION),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, selected), UiCommandResultValueData::None);
    let range = |start, end| {
        UiPropertyValueData::Range(UiRange {
            start,
            end,
            class: UiStringRef::EMPTY,
        })
    };
    assert_eq!(served_property(&world, read), range(1, 5));
    assert_eq!(served(&world, replaced), UiCommandResultValueData::None);
    assert_eq!(
        served_property(&world, caret),
        range(2, 2),
        "the caret follows the text put in"
    );
    let store = world.resource::<acacia_ui_mount::mounted::UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.resolve(field).expect("the handle is live");
    assert_eq!(state.direct_text_content(node).as_deref(), Some("ly"));
}

#[test]
fn text_ranges_are_written_by_their_identifier() {
    let (mut world, canvas) = world(CONTROLS);
    let field = element(&world, canvas, "field");

    let (written, unknown) = queue(&mut world, |commands| {
        let keyword = commands.ranges_property(&[(0..3, "kw")]);
        let missing = commands.ranges_property(&[(0..3, "missing")]);
        (
            commands.set(field, UiPropertyId::TEXT_RANGES, keyword),
            commands.set(field, UiPropertyId::TEXT_RANGES, missing),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, written), UiCommandResultValueData::None);
    assert_eq!(refused(&world, unknown), UiCommandError::WrongValueKind);
    let store = world.resource::<acacia_ui_mount::mounted::UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.resolve(field).expect("the handle is live");
    let view = state.view();
    let live = view.live_node(node).expect("the handle is live");
    let ranges: Vec<_> = live
        .state()
        .text_ranges
        .iter()
        .map(|range| (range.source.start, range.source.end))
        .collect();
    assert_eq!(ranges, [(0, 3)]);
}

#[test]
fn a_selected_index_is_read_as_an_integer_and_cleared_to_no_value() {
    let (mut world, canvas) = world(CONTROLS);
    let pick = element(&world, canvas, "pick");

    let (write, read, clear, cleared) = queue(&mut world, |commands| {
        (
            commands.set_selected_index(pick, Some(1)),
            commands.get_selected_index(pick),
            commands.set_selected_index(pick, None),
            commands.get_selected_index(pick),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    assert_eq!(served_property(&world, read), UiPropertyValueData::Integer(1));
    assert_eq!(served(&world, clear), UiCommandResultValueData::None);
    assert_eq!(served(&world, cleared), UiCommandResultValueData::None);
}

#[test]
fn a_vector_material_property_reads_back_as_written() {
    let (mut world, canvas) = world(CONTROLS);
    let card = element(&world, canvas, "card");

    let written = queue(&mut world, |commands| {
        commands.set_material_property(card, "bounds", UiValue::vec4([0.1, 0.2, 0.3, 0.4]))
    });
    frame(&mut world);
    assert_eq!(served(&world, written), UiCommandResultValueData::None);

    let read = queue(&mut world, |commands| commands.get_material_property(card, "bounds"));
    frame(&mut world);
    let UiCommandResultValueData::Value(value) = served(&world, read) else {
        panic!("a material property reads back as a value");
    };
    assert_eq!(value.data(), Ok(UiValueData::Vec4([0.1, 0.2, 0.3, 0.4])));
}

#[test]
fn a_window_command_reaches_only_the_canvases_of_its_window() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let elsewhere = WINDOW + 9;

    let (focused, cleared, unmounted_clear, unmounted_move) = queue(&mut world, |commands| {
        (
            commands.focus(go),
            commands.clear_focus(WINDOW),
            commands.clear_focus(elsewhere),
            commands.move_focus(elsewhere, UiFocusDirection::Next),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, focused), UiCommandResultValueData::None);
    assert_eq!(served(&world, cleared), UiCommandResultValueData::None);
    assert_eq!(refused(&world, unmounted_clear), UiCommandError::UnknownElement);
    assert_eq!(refused(&world, unmounted_move), UiCommandError::UnknownElement);
    assert_eq!(snapshot(&world).documents()[0].focused.get(), None);
}

#[test]
fn a_document_and_its_elements_are_found_by_instance_and_authored_id() {
    let (mut world, canvas) = world(CONTROLS);
    let mounted = instance(&world, canvas);
    let caption = element(&world, canvas, "caption");
    let bits = (u64::from(canvas.generation()) << 32) | u64::from(canvas.index());
    let absent = UiDocumentInstanceId::new(mounted.get().wrapping_add(1));

    let (document, found, missing, other) = queue(&mut world, |commands| {
        (
            commands.document_instance(bits),
            commands.find_element(mounted, "caption"),
            commands.find_element(mounted, "nothing"),
            commands.find_element(absent, "caption"),
        )
    });
    frame(&mut world);

    assert_eq!(
        served(&world, document),
        UiCommandResultValueData::DocumentInstance(mounted)
    );
    assert_eq!(served(&world, found), UiCommandResultValueData::Element(caption));
    assert_eq!(refused(&world, missing), UiCommandError::UnknownElement);
    assert_eq!(refused(&world, other), UiCommandError::UnknownElement);
}

#[test]
fn a_collection_is_written_through_the_mount_that_declares_it() {
    let (mut world, canvas) = world(ROWS);
    let mounted = instance(&world, canvas);
    let rows = UiCollectionId::from_name("rows");
    let undeclared = UiCollectionId::from_name("columns");

    let (replaced, diffed, count, unknown) = queue(&mut world, |commands| {
        let records = [row(commands, 1, "first"), row(commands, 2, "second")];
        let replaced = commands.replace_collection(mounted, rows, &records);
        let diffed = commands.apply_collection_diff(
            mounted,
            rows,
            &[UiCollectionChange::new(UiCollectionChangeData::Remove(
                UiCollectionKey::integer(1),
            ))],
        );
        (
            replaced,
            diffed,
            commands.collection_count(mounted, rows),
            commands.replace_collection(mounted, undeclared, &[]),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, replaced), UiCommandResultValueData::None);
    assert_eq!(served(&world, diffed), UiCommandResultValueData::None);
    let UiCommandResultValueData::Value(count) = served(&world, count) else {
        panic!("a count is a value");
    };
    assert_eq!(count.data(), Ok(UiValueData::Integer(1)));
    assert_eq!(refused(&world, unknown), UiCommandError::UnknownElement);
}
