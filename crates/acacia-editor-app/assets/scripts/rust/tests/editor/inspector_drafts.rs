use super::*;

#[test]
fn inspector_channel_edit_commits_once_and_rejects_invalid_input() {
    let (mut app, thread, entity) = fixture();
    assert!(
        thread
            .handle()
            .command(|session| session.new_world(None))
            .unwrap()
            .is_success()
    );
    assert!(
        thread
            .handle()
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    let before = thread
        .handle()
        .read()
        .snapshot
        .selected_node_position
        .clone();
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "12.5");
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before,
        "typing must not create partial edits"
    );
    submit_field(&mut app, entity, source);
    let after = thread
        .handle()
        .read()
        .snapshot
        .selected_node_position
        .clone();
    assert_ne!(after, before);
    assert!(after.contains("12.5"), "{after}");
    let source = position_source(&app, &thread, entity);
    let displayed = acacia_ui_mount::presentation_text(
        app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
        source.element,
    )
    .unwrap();
    type_field(&mut app, entity, &source, "not a number");
    submit_field(&mut app, entity, source.clone());
    assert_eq!(
        acacia_ui_mount::presentation_text(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            source.element
        )
        .unwrap(),
        displayed
    );
    type_field(&mut app, entity, &source, "99");
    finish_field(
        &mut app,
        entity,
        source.clone(),
        acacia_ui_api::UiEventId::Submit.at(acacia_ui_api::UiEventPhase::Cancel),
    );
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        after
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            source.element
        )
        .unwrap(),
        displayed
    );
    let snapshot = thread.handle().read();
    assert_eq!(snapshot.snapshot.selected_node_position, after);
    assert!(
        !snapshot
            .snapshot
            .presentation
            .inspector
            .field_feedback
            .message
            .is_empty()
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before,
        "one undo must restore the entire field edit"
    );
    run_until_idle(&mut app);
    assert_eq!(
        acacia_ui_mount::presentation_binding(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            acacia_ui_api::UiBindingId::from_name("inspector-error"),
        )
        .unwrap(),
        Some(acacia_ui_mount::UiBindingValue::Text(String::new())),
        "undo must hide feedback for the rejected value's obsolete edit stamp"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_draft_cannot_edit_a_new_selection() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    let original_node = thread.handle().read().snapshot.selected_node_id.clone();
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "77");
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    let selected = thread.handle().read();
    assert_ne!(selected.snapshot.selected_node_id, original_node);
    let before = selected.snapshot.selected_node_position.clone();
    submit_field(&mut app, entity, source);
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before
    );
    assert!(
        !thread
            .handle()
            .read()
            .snapshot
            .presentation
            .inspector
            .field_feedback
            .message
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint parks text focus once the inspector's target changes
/// (`surface_sync.rs:19, 50, 86`): the focused field blurs and its unsaved
/// edit is dropped, never committed to either target.
#[test]
fn a_new_inspector_target_blurs_the_field_and_drops_its_edit() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
        })
        .unwrap();
    run_until_idle(&mut app);
    let original = fields::panel(&thread).target;
    let name = menus::point(&app, entity, "inspector-name", None);
    click_at(&mut app, name);
    let (field, source) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("inspector-name").unwrap();
        let node = document.resolve(field).unwrap();
        assert_eq!(
            document.focused_node,
            Some(node),
            "a click focuses the name"
        );
        (field, acacia_ui_mount::UiActionSource::new(document, node))
    };
    type_field(&mut app, entity, &source, "Parked");
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    let target = fields::panel(&thread).target;
    assert_ne!(target.id, original.id);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(document.focused_node, None, "the field blurs");
        assert_eq!(
            acacia_ui_mount::presentation_text(document, field).unwrap(),
            target.name
        );
    }
    let snapshot = thread.handle().read().snapshot;
    assert!(
        snapshot.nodes.iter().all(|node| node.name != "Parked"),
        "the edit commits to neither node"
    );
    assert!(
        snapshot
            .presentation
            .inspector
            .field_feedback
            .message
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A key typed after the press that focuses a field, before the frame that
/// handles the press, belongs to the field. It edits the name, and the
/// window's shortcut scope, which deletes the selection on Backspace, leaves
/// it: the scope reads that the window takes text in the same frame focus
/// moved in, not a frame later.
#[test]
fn key_in_the_focusing_frame_types_and_fires_no_shortcut() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let nodes = shortcut_scope::node_count(&thread);
    let shown = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("inspector-name").unwrap();
        acacia_ui_mount::presentation_text(document, field).unwrap()
    };
    let name = shown(&app);
    let point = menus::point(&app, entity, "inspector-name", None);
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["LeftButton"]);
    for pressed in [true, false] {
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::KeyboardInput {
                control_path: "Keyboard/Backspace".to_owned(),
                pressed,
            },
        });
    }
    host_frame(&mut app);
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(
        shortcut_scope::node_count(&thread),
        nodes,
        "the scope leaves the key to the field"
    );
    assert_eq!(
        shown(&app),
        name[..name.len() - 1],
        "the key edits the field it was typed into"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// With a draft typed into one field, the first click on a dropdown below it
/// opens the dropdown, though the pointer moved a little across it between
/// the press and the release.
#[test]
fn click_on_second_field_after_drafting_the_first_reaches_it() {
    let (mut app, thread, entity) = inspector_chrome::mixed();
    let rows = fields::panel(&thread).rows;
    let row = |key: &str| rows.iter().find(|row| row.field_key == key).unwrap();
    let index = rows
        .iter()
        .position(|row| row.field_key == "before")
        .unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let before = fields::element(&app, entity, row("before"), "field-value");
    let point = hierarchy::center(&app, entity, before);
    click_at(&mut app, point);
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
            "5".into(),
        )),
    });
    run_until_idle(&mut app);
    assert_eq!(
        press_focus::focused(&app),
        Some(before),
        "the draft is open"
    );

    let picker = fields::element(&app, entity, row("mode"), "field-picker");
    let [x, y] = hierarchy::center(&app, entity, picker);
    pointer_frame(&mut app, [x - 2.0, y], true);
    run_until_idle(&mut app);
    pointer_frame(&mut app, [x + 2.0, y + 1.0], true);
    run_until_idle(&mut app);
    pointer_frame(&mut app, [x + 2.0, y + 1.0], false);
    run_until_idle(&mut app);
    let open = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let popup = document.element_handle("field-picker-popup").unwrap();
        document
            .view()
            .is_open_popup(document.resolve(popup).unwrap())
    };
    assert!(open, "the click reaches the dropdown and opens it");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
