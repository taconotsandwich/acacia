use super::*;

pub(super) fn roots(thread: &SessionThread) -> (String, String) {
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let first = session.snapshot().selected_node_id;
            session.clear_selection();
            assert!(session.create_node().is_success());
            (first, session.snapshot().selected_node_id)
        })
        .unwrap()
}

pub(super) fn source(
    app: &App,
    entity: acacia_core::Entity,
    key: &str,
    local: &str,
) -> acacia_ui_mount::UiActionSource {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document
        .collection_item_handle(
            document.element_handle("hierarchy").unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    acacia_ui_mount::UiActionSource::new(document, document.resolve(element).unwrap())
}

pub(super) fn center(
    app: &App,
    entity: acacia_core::Entity,
    element: acacia_ui_api::UiElementId,
) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn secondary(app: &mut App, point: [f32; 2]) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    run_until_idle(app);
}

pub(super) fn context(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let source = source(app, entity, key, "hierarchy-row");
    let point = center(app, entity, source.element);
    secondary(app, point);
}

pub(super) fn menu_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle("hierarchy-menu").unwrap())
            .unwrap(),
    )
}

fn command(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let point = menus::point(app, entity, "hierarchy-menu", Some(id));
    click_at(app, point);
}

fn native_request(app: &mut App) -> acacia_window::WindowContextMenuRequest {
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap()
}

#[test]
fn native_hierarchy_menu_uses_the_captured_selection_and_rejects_stale_results() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set_native(true);
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.len();
    context(&mut app, entity, &first);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert_eq!(request.window, PRIMARY_WINDOW_ID);
    assert_eq!(request.menu.id, "hierarchy-menu");
    assert!(request.menu.item("hierarchy-duplicate").unwrap().enabled);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(
            !document.view().is_open_popup(
                document
                    .resolve(document.element_handle("hierarchy-menu").unwrap())
                    .unwrap()
            )
        );
    }
    assert!(
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .finish_context(
                request.window,
                request.id,
                Ok(Some("hierarchy-duplicate".into()))
            )
    );
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before + 1);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    context(&mut app, entity, &first);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    thread
        .handle()
        .command(move |session| session.select_node(&second))
        .unwrap();
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(
            request.window,
            request.id,
            Ok(Some("hierarchy-delete".into())),
        );
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before);
    context(&mut app, entity, &first);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(request.window, request.id, Ok(None));
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint opens the node menu only from a row's right-press; the blank area
/// under the rows takes only a left click, which clears the selection.
#[test]
fn a_secondary_press_below_the_rows_opens_no_menu_and_a_click_there_clears_the_selection() {
    let (mut app, thread, entity) = fixture();
    let (_, second) = roots(&thread);
    run_until_idle(&mut app);
    let row = source(&app, entity, &second, "hierarchy-row");
    let [x, y] = center(&app, entity, row.element);
    let blank = [x, y + 60.0];
    for native in [false, true] {
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .set_native(native);
        run_until_idle(&mut app);
        secondary(&mut app, blank);
        assert!(!menu_open(&app, entity), "native: {native}");
        assert!(
            app.world
                .resource_mut::<acacia_window::WindowMenus>()
                .take_context_requests()
                .is_empty()
        );
        assert_eq!(
            thread.handle().read().snapshot.selected_node_ids,
            vec![second.clone()]
        );
    }
    click_at(&mut app, blank);
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    assert_eq!(
        thread.handle().read().snapshot.undo_label,
        "Clear selection"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The chevron keeps its secondary press, as Slint's does: a right press on
/// it raises no row menu and leaves the selection alone, where one on the
/// row still raises the menu for that row.
#[test]
fn a_secondary_press_on_the_chevron_opens_no_menu_and_keeps_the_selection() {
    let (mut app, thread, entity) = fixture();
    let (parent, child) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let parent = session.snapshot().selected_node_id;
            assert!(session.create_node().is_success());
            (parent, session.snapshot().selected_node_id)
        })
        .unwrap();
    run_until_idle(&mut app);
    for native in [false, true] {
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .set_native(native);
        run_until_idle(&mut app);
        let chevron = source(&app, entity, &parent, "hierarchy-disclosure");
        let point = center(&app, entity, chevron.element);
        secondary(&mut app, point);
        assert!(!menu_open(&app, entity), "native: {native}");
        assert!(
            app.world
                .resource_mut::<acacia_window::WindowMenus>()
                .take_context_requests()
                .is_empty()
        );
        assert_eq!(
            thread.handle().read().snapshot.selected_node_ids,
            vec![child.clone()]
        );
    }
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set_native(false);
    run_until_idle(&mut app);
    context(&mut app, entity, &parent);
    assert!(menu_open(&app, entity));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![parent]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn entries(menu: &acacia_window::WindowMenu) -> Vec<(String, bool)> {
    menu.entries
        .iter()
        .map(|entry| match entry {
            acacia_window::WindowMenuEntry::Item(item) => (item.label.clone(), item.enabled),
            acacia_window::WindowMenuEntry::Menu(menu) => {
                (format!("{} >", menu.label), menu.enabled)
            }
            acacia_window::WindowMenuEntry::System(_) => ("system".into(), false),
            acacia_window::WindowMenuEntry::Separator => ("-".into(), false),
        })
        .collect()
}

/// The row menu carries Slint's items, labels and enable rules. Its Create
/// Child Node lists only the registered node declarations, so with none it is
/// a plain item that just closes the menu.
#[test]
fn hierarchy_menu_matches_the_slint_items_and_their_enable_rules() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set_native(true);
    run_until_idle(&mut app);
    let expected = |single: bool, mark: &str| {
        let mut rows = vec![
            ("Create Child Node".to_owned(), true),
            ("Add Component…".to_owned(), single),
            ("-".to_owned(), false),
            ("Rename".to_owned(), single),
            ("Duplicate".to_owned(), true),
            ("Save as Node Asset".to_owned(), single),
            (
                "Mark for Reparent (or drag a row to move it directly)".to_owned(),
                true,
            ),
        ];
        rows.push(if mark.is_empty() {
            ("Move Marked Here (nothing marked)".to_owned(), false)
        } else {
            (format!("Move Marked Here ({mark})"), true)
        });
        rows.extend([("-".to_owned(), false), ("Delete".to_owned(), true)]);
        rows
    };
    context(&mut app, entity, &first);
    let request = native_request(&mut app);
    assert_eq!(entries(&request.menu), expected(true, ""));
    let before = thread.handle().read().snapshot.nodes.clone();
    assert!(
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .finish_context(
                request.window,
                request.id,
                Ok(Some("hierarchy-create".into()))
            )
    );
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);

    context(&mut app, entity, &first);
    let request = native_request(&mut app);
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(
            request.window,
            request.id,
            Ok(Some("hierarchy-mark".into())),
        );
    run_until_idle(&mut app);
    let selection = vec![first.clone(), second.clone()];
    thread
        .handle()
        .command(move |session| session.select_nodes(&selection))
        .unwrap();
    run_until_idle(&mut app);
    context(&mut app, entity, &second);
    let request = native_request(&mut app);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.selected_node_ids.len(), 2);
    let (_, mark) = acacia_editor::presentation::hierarchy::reparent_mark(&snapshot);
    assert!(!mark.is_empty());
    assert_eq!(entries(&request.menu), expected(false, &mark));
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(request.window, request.id, Ok(None));
    run_until_idle(&mut app);

    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set_native(false);
    run_until_idle(&mut app);
    context(&mut app, entity, &first);
    assert!(menu_open(&app, entity));
    command(&mut app, entity, "hierarchy-create");
    assert!(!menu_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Escape closes the open row menu the way Slint's popup takes it, and the
/// selection the right-press settled stays.
#[test]
fn escape_closes_the_hierarchy_menu_and_keeps_the_selection() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = roots(&thread);
    run_until_idle(&mut app);
    context(&mut app, entity, &first);
    assert!(menu_open(&app, entity));
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut app);
    assert!(!menu_open(&app, entity));
    assert_eq!(
        thread.handle().read().snapshot.selected_node_ids,
        vec![first.clone()]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_context_preserves_multi_selection_for_duplicate_and_delete() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    let selection = vec![first.clone(), second.clone()];
    thread
        .handle()
        .command(move |session| session.select_nodes(&selection))
        .unwrap();
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &first);
    assert_eq!(thread.handle().read().snapshot.selected_node_ids.len(), 2);
    command(&mut app, entity, "hierarchy-duplicate");
    assert_eq!(
        thread.handle().read().snapshot.nodes.len(),
        before.len() + 2
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    let selection = vec![first.clone(), second];
    let selected_count = selection.len();
    thread
        .handle()
        .command(move |session| session.select_nodes(&selection))
        .unwrap();
    run_until_idle(&mut app);
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-delete");
    assert_eq!(
        thread.handle().read().snapshot.nodes.len(),
        before.len() - selected_count
    );
    let undo = thread.handle().command(|session| session.undo()).unwrap();
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_inline_rename_commits_and_cancels_without_changing_node_identity() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = roots(&thread);
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-rename");
    let input = source(&app, entity, &first, "hierarchy-rename-input");
    assert_eq!(
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .documents()[0]
            .focused
            .get(),
        Some(input.element)
    );
    type_field(&mut app, entity, &input, "Camera rig");
    submit_field(&mut app, entity, input);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .name,
        "Camera rig"
    );
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-rename");
    let input = source(&app, entity, &first, "hierarchy-rename-input");
    type_field(&mut app, entity, &input, "discarded");
    finish_field(
        &mut app,
        entity,
        input,
        acacia_ui_api::UiEventId::Submit.at(acacia_ui_api::UiEventPhase::Cancel),
    );
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .name,
        "Camera rig"
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_mark_and_move_uses_history_and_discards_a_stale_context_action() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-mark");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .reparent_marked_node,
        first
    );
    context(&mut app, entity, &second);
    command(&mut app, entity, "hierarchy-reparent");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .parent_id
            .as_deref(),
        Some(second.as_str())
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    run_until_idle(&mut app);
    context(&mut app, entity, &first);
    thread
        .handle()
        .command(move |session| session.select_node(&second))
        .unwrap();
    command(&mut app, entity, "hierarchy-duplicate");
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_creation_submenu_uses_registered_node_declarations() {
    let (mut app, thread, entity) = service_fixture();
    let (parent, _) = roots(&thread);
    authoring::install_node(&mut app, &thread);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &parent);
    command(&mut app, entity, "submenu:hierarchy-create-menu");
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let menu = document.element_handle("hierarchy-create-menu").unwrap();
        let preset = document
            .collection_item_handle(
                menu,
                &acacia_ui_mount::UiSelectionKey::Text("node:test-node".into()),
                "menu-command",
            )
            .unwrap();
        center(&app, entity, preset)
    };
    click_at(&mut app, point);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.nodes.len(), before.len() + 1);
    let child = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(parent.as_str()));
    assert_eq!(child.name, "Test Node");
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A row fills while the pointer rests on its label, the way Slint fills a
/// hierarchy row while the TouchArea covering it is hovered: `:hover` holds on
/// the row the label sits in.
#[test]
fn a_hierarchy_row_fills_while_the_pointer_rests_on_its_label() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = roots(&thread);
    run_until_idle(&mut app);
    let row = source(&app, entity, &first, "hierarchy-row");
    let fill = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let color = document
            .style(document.resolve(row.element).unwrap())
            .background_color;
        [color.r, color.g, color.b, color.a]
    };
    let (label, height) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, row.element);
        (
            source(&app, entity, &first, "hierarchy-label"),
            rect.unwrap().height.get(),
        )
    };
    let on_label = center(&app, entity, label.element);

    pointer_frame(&mut app, on_label, false);
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            document.hovered_node,
            Some(document.resolve(label.element).unwrap()),
            "the pointer rests on the label"
        );
    }
    let hover = 24.0 / 255.0;
    assert!(
        fill(&app)
            .iter()
            .zip([hover, hover, hover, 1.0])
            .all(|(channel, expected)| (channel - expected).abs() < 0.001),
        "{:?}",
        fill(&app)
    );

    // On the next row down, this one is bare again.
    pointer_frame(&mut app, [on_label[0], on_label[1] + height], false);
    run_until_idle(&mut app);
    assert_eq!(fill(&app)[3], 0.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
