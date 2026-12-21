// -----------------------------------------------------------------------
// The command pass: each queued command reaches the mount that owns it
// -----------------------------------------------------------------------

/// A writable text run, a text field, a select and a plain box.
const CONTROLS: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>.kw { color: #00ff00; }</style></head><body>"#,
    r#"<label id="caption">old</label>"#,
    r#"<input id="field" type="text" value="let x"></input>"#,
    r#"<select id="pick"><option value="alpha">Alpha</option><option value="beta">Beta</option></select>"#,
    r#"<button id="go">Go</button>"#,
    r#"<div id="card"></div>"#,
    r#"</body></html>"#,
);

/// A list whose rows a script supplies.
const ROWS: &str = concat!(
    r#"<!DOCTYPE html><html><head>"#,
    r#"<template name="row"><div id="row" acacia-item-key="$key">"#,
    r#"<label id="label" acacia-bind-text="$item.label"></label></div></template>"#,
    r#"</head><body><div id="list" acacia-items="rows" acacia-item-template="row"></div></body></html>"#,
);

/// The property value one served read carries.
fn served_property(world: &World, command: UICommandId) -> UIPropertyValueData {
    match served(world, command) {
        UICommandResultValueData::Property(value) => value.data().expect("a value decodes"),
        other => panic!("expected a property value, got {other:?}"),
    }
}

/// The text `element` holds on `canvas`, read straight from the mount.
fn mounted_text(world: &World, canvas: Entity, element: Entity) -> String {
    let store = world.resource::<acacia_ui_mount::mounted::UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    acacia_ui_mount::presentation_text(world, state, element)
        .expect("the element holds text")
        .to_owned()
}

/// One row keyed `key` whose label reads `label`.
fn row(commands: &mut UIPresentationCommands, key: i64, label: &str) -> UICollectionRecord {
    let value = commands.text_value(label);
    commands.record(
        UICollectionKey::integer(key),
        &[UICollectionFieldValue {
            field: UICollectionFieldId::from_name("label"),
            value,
        }],
    )
}

#[test]
fn a_date_input_reads_and_takes_its_value_as_a_number_and_clearing_it_empties_it() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body><input type="date" id="day" value="1970-01-03">"#,
        r#"<input type="range" id="level" value="20"><div id="card"></div></body></html>"#,
    ));
    let [day, level, card] = ["day", "level", "card"].map(|id| element(&world, canvas, id));
    const DAY: f64 = 86_400_000.0;

    let held = |world: &World| {
        let store = world.resource::<acacia_ui_mount::mounted::UIDocumentStore>();
        let state = store.get(canvas).expect("the canvas is mounted");
        let node = acacia_ui_mount::presentation::element_of(world, state, day).expect("the input is mounted");
        let views = acacia_ui_mount::UIWorldViews::new(world);
        acacia_ui_mount::systems::controls::picker::value(views.tree(state), node).to_owned()
    };
    let (read, write) = queue(&mut world, |commands| {
        (
            commands.get_value_as_number(day),
            commands.set_value_as_number(day, Some(DAY * 4.5)),
        )
    });
    frame(&mut world);
    assert_eq!(served_property(&world, read), UIPropertyValueData::Number(2.0 * DAY));
    assert_eq!(served(&world, write), UICommandResultValueData::None);
    assert_eq!(held(&world), "1970-01-05", "a date is the day its number falls in");

    let (emptied, cleared, range, plain, unwritable) = queue(&mut world, |commands| {
        (
            commands.set_value_as_number(day, None),
            commands.get_value_as_number(day),
            commands.get_value_as_number(level),
            commands.get_value_as_number(card),
            commands.set_value_as_number(card, Some(1.0)),
        )
    });
    frame(&mut world);
    assert_eq!(served(&world, emptied), UICommandResultValueData::None);
    assert_eq!(held(&world), "");
    assert_eq!(
        served(&world, cleared),
        UICommandResultValueData::None,
        "an empty date holds no number"
    );
    assert_eq!(served_property(&world, range), UIPropertyValueData::Number(20.0));
    assert_eq!(refused(&world, plain), UICommandError::WrongValueKind);
    assert_eq!(refused(&world, unwritable), UICommandError::PropertyNotWritable);
}

#[test]
fn a_write_is_applied_before_the_read_behind_it_and_both_are_answered() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let (write, read) = queue(&mut world, |commands| {
        (commands.set_text(caption, "new"), commands.get_text(caption))
    });
    frame(&mut world);

    assert_eq!(served(&world, write), UICommandResultValueData::None);
    assert_eq!(served_text(&world, read), "new");
    assert_eq!(mounted_text(&world, canvas, caption), "new");
    assert!(
        world.resource::<UIPresentationCommands>().is_empty(),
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
            commands.get_text_selection(field),
            commands.try_replace_selection(field, "y"),
            commands.get_text_selection(field),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, selected), UICommandResultValueData::None);
    let range = |start, end| {
        UIPropertyValueData::Range(UITextRange {
            start,
            end,
            class: UIStringRef::EMPTY,
        })
    };
    assert_eq!(served_property(&world, read), range(1, 5));
    assert_eq!(served(&world, replaced), UICommandResultValueData::None);
    assert_eq!(
        served_property(&world, caret),
        range(2, 2),
        "the caret follows the text put in"
    );
    let store = world.resource::<acacia_ui_mount::mounted::UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.resolve(&world, field).expect("the handle is live");
    assert_eq!(state.direct_text_content(&world, node).as_deref(), Some("ly"));
}

#[test]
fn text_ranges_are_written_through_their_typed_command() {
    let (mut world, canvas) = world(CONTROLS);
    let field = element(&world, canvas, "field");

    let (written, unknown) = queue(&mut world, |commands| {
        (
            commands.set_text_ranges(field, &[(0..3, "kw")]),
            commands.set_text_ranges(field, &[(0..3, "missing")]),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, written), UICommandResultValueData::None);
    assert_eq!(refused(&world, unknown), UICommandError::WrongValueKind);
    let store = world.resource::<acacia_ui_mount::mounted::UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.resolve(&world, field).expect("the handle is live");
    let views = acacia_ui_mount::UIWorldViews::new(&world);
    let control = views
        .tree(state)
        .control_component(node)
        .expect("the handle is live");
    let ranges: Vec<_> = control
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

    assert_eq!(served(&world, write), UICommandResultValueData::None);
    assert_eq!(served_property(&world, read), UIPropertyValueData::Integer(1));
    assert_eq!(served(&world, clear), UICommandResultValueData::None);
    assert_eq!(served(&world, cleared), UICommandResultValueData::None);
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
            commands.move_focus(elsewhere, UIFocusDirection::Next),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, focused), UICommandResultValueData::None);
    assert_eq!(served(&world, cleared), UICommandResultValueData::None);
    assert_eq!(refused(&world, unmounted_clear), UICommandError::UnknownElement);
    assert_eq!(refused(&world, unmounted_move), UICommandError::UnknownElement);
    assert_eq!(snapshot(&world).documents()[0].focused, None);
}

#[test]
fn a_document_and_its_elements_are_found_by_instance_and_authored_id() {
    let (mut world, canvas) = world(CONTROLS);
    let mounted = instance(&world, canvas);
    let caption = element(&world, canvas, "caption");
    let bits = (u64::from(canvas.generation()) << 32) | u64::from(canvas.index());
    let absent = UIDocumentInstanceId::new(mounted.value().wrapping_add(1));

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
        UICommandResultValueData::DocumentInstance(mounted)
    );
    assert_eq!(
        served(&world, found),
        UICommandResultValueData::Element(entity_to_u64(caption))
    );
    assert_eq!(refused(&world, missing), UICommandError::UnknownElement);
    assert_eq!(refused(&world, other), UICommandError::UnknownElement);
}

#[test]
fn a_collection_is_written_through_the_mount_that_declares_it() {
    let (mut world, canvas) = world(ROWS);
    let mounted = instance(&world, canvas);
    let rows = UICollectionId::from_name("rows");
    let undeclared = UICollectionId::from_name("columns");

    let (replaced, diffed, count, unknown) = queue(&mut world, |commands| {
        let records = [row(commands, 1, "first"), row(commands, 2, "second")];
        let replaced = commands.replace_collection(mounted, rows, &records);
        let diffed = commands.apply_collection_diff(
            mounted,
            rows,
            &[UICollectionChange::new(UICollectionChangeData::Remove(
                UICollectionKey::integer(1),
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

    assert_eq!(served(&world, replaced), UICommandResultValueData::None);
    assert_eq!(served(&world, diffed), UICommandResultValueData::None);
    let UICommandResultValueData::Value(count) = served(&world, count) else {
        panic!("a count is a value");
    };
    assert_eq!(count.data(), Ok(UIValueData::Integer(1)));
    assert_eq!(refused(&world, unknown), UICommandError::UnknownElement);
}

/// A host with a panel to mount a page at, and a menu written inside the
/// panel that it can open below `#anchor`, over the page.
const MOUNT_HOST: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#anchor { position: absolute; left: 20px; top: 20px; width: 40px; height: 10px; }"#,
    r#"#panel { position: absolute; left: 20px; top: 40px; width: 100px; height: 100px; }"#,
    r#"#menu { width: 60px; height: 30px; }"#,
    r#"</style></head><body><div id="anchor"></div>"#,
    r#"<div id="panel"><div id="menu"></div></div></body></html>"#,
);

/// A page filling whatever it is mounted at.
const MOUNT_PAGE: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#target { width: 100%; height: 100%; }"#,
    r#"</style></head><body><div id="target"></div></body></html>"#,
);

/// Mount the canvas `page` at the element of `host` with the authored id
/// `at`, to be placed there on the next frame.
fn mount_at(world: &mut World, page: Entity, host: Entity, at: &str) {
    let element = element(world, host, at);
    acacia_ui_mount::test_support::systems::with_canvas_mut(world, page, |world, state| {
        state.mount = Some(acacia_ui_mount::systems::mount::CanvasMount::new(
            acacia_ui_mount::UICanvasMount { host, element },
        ));
        acacia_ui_mount::systems::canvas_sync::mark_canvas_layout_dirty(world, state);
    });
}

/// What a hit test queued for `at` on the primary window answers after a
/// frame: the element, and the point measured from its box.
fn hit_at(world: &mut World, at: [f32; 2]) -> (Option<Entity>, [f32; 2]) {
    let command = queue(world, |commands| {
        commands.hit_test_window(PRIMARY_WINDOW_ID.0, at[0], at[1])
    });
    frame(world);
    let UICommandResultValueData::HitTest(hit) = served(world, command) else {
        panic!("a hit test answers a hit");
    };
    (
        (hit.element != 0).then(|| u64_to_entity(hit.element)),
        [hit.local_x, hit.local_y],
    )
}

#[test]
fn hit_test_window_answers_for_a_mounted_canvas_and_a_host_popup_over_it() {
    let (mut world, host) = world(MOUNT_HOST);
    let page = add_canvas(&mut world, MOUNT_PAGE, PRIMARY_WINDOW_ID, 0);
    mount_at(&mut world, page, host, "panel");
    frame(&mut world);
    let target = element(&world, page, "target");
    let menu = element(&world, host, "menu");
    assert_ne!(target, menu, "the two elements are told apart by their identity");

    assert_eq!(hit_at(&mut world, [50.0, 50.0]), (Some(target), [30.0, 10.0]));

    acacia_ui_mount::test_support::systems::with_canvas_mut(&mut world, host, |world, state| {
        let anchor = state.query_selector(world, "#anchor").expect("authored");
        let menu = state.query_selector(world, "#menu").expect("authored");
        let below = acacia_ui_api::UIPopupPlacement {
            side: acacia_ui_api::UIPopupSide::Bottom,
            alignment: acacia_ui_api::UIPopupAlignment::Start,
            offset: acacia_ui_api::UILengthPercentage {
                value: 0.0,
                unit: acacia_ui_api::UILengthPercentageUnit::Px,
            },
        };
        assert!(state.open_popup(
            world,
            menu,
            acacia_ui_mount::UIPopupAnchor::Element(anchor),
            below,
            acacia_ui_mount::UIPopupBehavior::default(),
        ));
    });
    frame(&mut world);

    assert_eq!(
        hit_at(&mut world, [50.0, 50.0]),
        (Some(menu), [30.0, 20.0]),
        "the menu is written inside the panel, and still drawn over the page mounted there"
    );
    assert_eq!(hit_at(&mut world, [70.0, 100.0]), (Some(target), [50.0, 60.0]));
}

/// A host with a button of its own and a panel to mount a page at.
const FOCUS_HOST: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#panel { position: absolute; left: 20px; top: 40px; width: 100px; height: 100px; }"#,
    r#"</style></head><body><button id="back">Back</button><div id="panel"></div></body></html>"#,
);

/// A page holding one button.
const FOCUS_PAGE: &str = r#"<!DOCTYPE html><html><body><button id="front">Front</button></body></html>"#;

#[test]
fn a_window_focus_command_reaches_a_mounted_canvas_before_its_host() {
    let (mut world, host) = world(FOCUS_HOST);
    // The page states an order below its host's, and is drawn over the host
    // at the panel all the same, so a click there reaches the page first.
    let page = add_canvas(&mut world, FOCUS_PAGE, PRIMARY_WINDOW_ID, -1);
    mount_at(&mut world, page, host, "panel");
    frame(&mut world);
    let front = element(&world, page, "front");
    let focused = |world: &World| -> [Option<Entity>; 2] {
        [host, page].map(|canvas| {
            let documents = snapshot(world);
            let document = documents.documents().iter().find(|document| document.canvas == canvas);
            document.expect("each canvas publishes its document").focused
        })
    };

    let moved = queue(&mut world, |commands| commands.move_focus(WINDOW, UIFocusDirection::Next));
    frame(&mut world);
    assert_eq!(
        served(&world, moved),
        UICommandResultValueData::Element(entity_to_u64(front)),
        "focus moves on the page, which the window meets before its host"
    );
    assert_eq!(
        focused(&world),
        [Some(front), Some(front)],
        "the host's own button keeps no focus, and the host reports the focus of the page mounted in it"
    );

    let cleared = queue(&mut world, |commands| commands.clear_focus(WINDOW));
    frame(&mut world);
    assert_eq!(served(&world, cleared), UICommandResultValueData::None);
    assert_eq!(
        focused(&world),
        [None, None],
        "clearing the window's focus clears it on the page mounted in it"
    );
}

/// A listener callable that counts its own release.
struct CountedListener {
    owner: acacia_ui_api::UIListenerHostKind,
    instance: Option<u64>,
    released: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl acacia_ui_api::UIListenerCallback for CountedListener {
    fn call(
        &self,
        _: &mut World,
        _: acacia_ui_api::UIListenerCall<'_>,
        _: &mut acacia_ui_api::UIDispatchOutcome,
    ) {
    }

    fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
        self.owner
    }

    fn owner_instance(&self) -> Option<u64> {
        self.instance
    }
}

impl Drop for CountedListener {
    fn drop(&mut self) {
        self.released.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Register a click listener on `element` by a direct batch whose resolver
/// turns `callback` into a `CountedListener`, answering the command's result
/// and the release counter of the callable it made, if it made one.
fn add_listener(
    world: &mut World,
    element: Entity,
    callback: u64,
    owner: acacia_ui_api::UIListenerHostKind,
    instance: Option<u64>,
) -> (
    Result<acacia_ui_api::UIListenerId, UICommandError>,
    Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
) {
    let add = batch(|writer| {
        let event_type = writer.push_str("click").unwrap();
        vec![UIPresentationCommandData::AddEventListener(acacia_ui_api::UICommandListener {
            command: UICommandId::new(1),
            element: entity_to_u64(element),
            callback,
            event_type,
            options: acacia_ui_api::UIListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: false.into(),
            },
        })]
    });
    let mut made = None;
    let answer = execute_presentation_message(world, &add, &mut |value| {
        assert_eq!(value, callback, "the resolver is asked for the value the command names");
        let released = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        made = Some(std::sync::Arc::clone(&released));
        Some(std::sync::Arc::new(CountedListener {
            owner,
            instance,
            released,
        }))
    })
    .expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    let outcome = match result.error.get() {
        Some(error) => Err(error),
        None => match result.value.data().expect("a value decodes") {
            UICommandResultValueData::Listener(listener) => Ok(listener),
            other => panic!("AddEventListener answers with a listener id, not {other:?}"),
        },
    };
    (outcome, made)
}

fn released(counter: &std::sync::Arc<std::sync::atomic::AtomicUsize>) -> usize {
    counter.load(std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn a_direct_batch_registers_a_listener_and_the_command_pass_removes_it() {
    use acacia_ui_api::UIListenerHostKind;
    use acacia_ui_mount::action_events::has_listener;

    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let event = UIEventId::Click.at(UIEventPhase::End);
    let attached = |world: &World| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        has_listener(world, state, state.resolve(world, go).unwrap(), event)
    };
    let (listener, made) = add_listener(&mut world, go, 42, UIListenerHostKind::Managed, None);
    let listener = listener.expect("a live element takes the listener");
    let made = made.expect("the resolver made the callable");
    assert_ne!(listener.value(), 0);
    assert!(attached(&world));
    assert_eq!(released(&made), 0, "the slot holds the callable");

    let removed = queue(&mut world, |commands| commands.remove_event_listener(go, listener));
    frame(&mut world);
    assert!(matches!(served(&world, removed), UICommandResultValueData::Boolean(value) if value.get()));
    assert!(!attached(&world));
    assert_eq!(released(&made), 1, "removing the listener releases its callable");

    let removed_again = queue(&mut world, |commands| commands.remove_event_listener(go, listener));
    frame(&mut world);
    assert!(matches!(
        served(&world, removed_again),
        UICommandResultValueData::Boolean(value) if !value.get()
    ));
}

#[test]
fn the_resolver_is_asked_only_for_a_listener_the_batch_installs() {
    use acacia_ui_api::UIListenerHostKind::Managed;

    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let stale = Entity::new(go.index(), go.generation() + 1);
    let unknown = Entity::new(u32::MAX - 1, 1);

    let (outcome, made) = add_listener(&mut world, stale, 7, Managed, None);
    assert_eq!(outcome, Err(UICommandError::StaleGeneration));
    assert!(made.is_none(), "a refused listener leaves its callable with the caller");
    let (outcome, made) = add_listener(&mut world, unknown, 7, Managed, None);
    assert_eq!(outcome, Err(UICommandError::UnknownElement));
    assert!(made.is_none());

    let refusing = batch(|writer| {
        let event_type = writer.push_str("click").unwrap();
        vec![UIPresentationCommandData::AddEventListener(acacia_ui_api::UICommandListener {
            command: UICommandId::new(1),
            element: entity_to_u64(go),
            callback: 7,
            event_type,
            options: acacia_ui_api::UIListenerOptions {
                capture: false.into(),
                passive: false.into(),
                once: false.into(),
            },
        })]
    });
    let answer = execute_presentation_message(&mut world, &refusing, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(
        result.error.get(),
        Some(UICommandError::TransactionRejected),
        "a caller that holds no callable for the value is refused"
    );
    crate::apply_presentation_messages(&mut world, &[refusing]);
    frame(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert!(
        !acacia_ui_mount::action_events::has_listener(
            &world,
            state,
            state.resolve(&world, go).unwrap(),
            UIEventId::Click.at(UIEventPhase::End)
        ),
        "a batch recorded on another thread installs no listener"
    );
}

#[test]
fn canvas_ownership_helpers_distinguish_canvases_and_elements() {
    use acacia_ui_api::UIListenerHostKind;

    let (mut world, first) = world(CONTROLS);
    let second = add_canvas(&mut world, CONTROLS, PRIMARY_WINDOW_ID, 1);
    frame(&mut world);
    let go_first = element(&world, first, "go");
    let go_second = element(&world, second, "go");

    assert!(crate::canvas_owns_element(&world, first, go_first));
    assert!(!crate::canvas_owns_element(&world, second, go_first));
    assert!(crate::canvas_owns_element(&world, second, go_second));
    assert!(!crate::canvas_owns_element(&world, first, go_second));

    let (listener, _made) = add_listener(&mut world, go_first, 1, UIListenerHostKind::Rust, Some(3));
    let listener = listener.expect("a live element takes the listener");
    assert!(crate::canvas_owns_listener(&world, first, go_first, listener));
    assert!(!crate::canvas_owns_listener(&world, second, go_first, listener));
    assert!(!crate::canvas_owns_listener(&world, first, go_second, listener));
}

#[test]
fn removing_an_owners_listeners_releases_only_theirs() {
    use acacia_ui_api::UIListenerHostKind::{Managed, Rust};

    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let card = element(&world, canvas, "card");
    let added = [
        add_listener(&mut world, go, 1, Rust, Some(3)),
        add_listener(&mut world, card, 2, Rust, Some(4)),
        add_listener(&mut world, go, 3, Managed, None),
    ];
    let [(first, first_made), (second, second_made), (managed, managed_made)] =
        added.map(|(listener, made)| (listener.expect("a live element takes it"), made.expect("made")));

    crate::remove_listeners_of(&mut world, Rust, Some(3));
    assert_eq!(
        [released(&first_made), released(&second_made), released(&managed_made)],
        [1, 0, 0]
    );
    assert!(!crate::canvas_owns_listener(&world, canvas, go, first));
    assert!(crate::canvas_owns_listener(&world, canvas, card, second));

    crate::remove_listeners_of(&mut world, Managed, None);
    assert_eq!(
        [released(&first_made), released(&second_made), released(&managed_made)],
        [1, 0, 1]
    );
    assert!(!crate::canvas_owns_listener(&world, canvas, go, managed));
    assert!(crate::canvas_owns_listener(&world, canvas, card, second));
}
