use super::*;
use acacia_window::{WindowInputFrames, WindowMenus};

fn node_point(app: &App, entity: acacia_core::Entity) -> [f32; 2] {
    let node = item(
        app,
        entity,
        "graph-items",
        &format!("node:{SOURCE}"),
        "graph-node",
    );
    let store = app.world.resource::<UiDocumentStore>();
    let rect =
        acacia_ui::presentation_element_rect(&app.world, store.get(entity).unwrap(), node).unwrap();
    [rect.x + 40.0, rect.y + 12.0]
}

fn open_context(app: &mut App, point: [f32; 2]) {
    for buttons in [&["RightButton"][..], &[][..]] {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
        app.update();
    }
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    settle(app);
}

fn context_command(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let command = item(app, entity, "graph-context", key, "menu-command");
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let rect =
            acacia_ui::presentation_element_rect(&app.world, store.get(entity).unwrap(), command)
                .unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(app, point);
}

#[test]
fn native_graph_menu_preserves_its_target_when_the_authored_popup_closes() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    settle(&mut app);
    let before = std::fs::read(&source).unwrap();
    let point = node_point(&app, entity);
    open_context(&mut app, point);
    let request = app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert_eq!(request.menu.id, "graph-context");
    app.world.resource_mut::<WindowMenus>().finish_context(
        request.window,
        request.id,
        Ok(Some("duplicate".into())),
    );
    settle(&mut app);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let point = node_point(&app, entity);
    open_context(&mut app, point);
    let request = app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    thread
        .handle()
        .command(|session| {
            session
                .set_graph_node_property_by_text(SOURCE, "factor", "0.1")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    app.world.resource_mut::<WindowMenus>().finish_context(
        request.window,
        request.id,
        Ok(Some("delete".into())),
    );
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_edit_menu_retains_its_target_and_routes_duplicate_to_the_graph() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let point = node_point(&app, entity);
    click_at(&mut app, point);
    super::super::menus::open(&mut app, entity, "menu-edit");
    let point = super::super::menus::point(&app, entity, "menu-edit", Some("duplicate"));
    click_at(&mut app, point);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    assert!(app
        .world
        .resource_mut::<WindowMenus>()
        .activate(PRIMARY_WINDOW_ID, "undo", false));
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let point = node_point(&app, entity);
    click_at(&mut app, point);
    assert!(app
        .world
        .resource_mut::<WindowMenus>()
        .activate(PRIMARY_WINDOW_ID, "copy", false));
    settle(&mut app);
    assert!(app
        .world
        .resource_mut::<WindowMenus>()
        .activate(PRIMARY_WINDOW_ID, "paste", false));
    settle(&mut app);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_context_commands_use_the_captured_node_and_reject_a_changed_revision() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let point = node_point(&app, entity);
    open_context(&mut app, point);
    context_command(&mut app, entity, "copy");
    assert!(thread
        .handle()
        .with_session(|session| session.has_graph_clipboard())
        .unwrap());
    assert_eq!(std::fs::read(&source).unwrap(), before);
    open_context(&mut app, point);
    context_command(&mut app, entity, "duplicate");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let point = node_point(&app, entity);
    open_context(&mut app, point);
    thread
        .handle()
        .command(|session| {
            session
                .set_graph_node_property_by_text(SOURCE, "factor", "0.1")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    settle(&mut app);
    context_command(&mut app, entity, "delete");
    assert_eq!(std::fs::read(&source).unwrap(), external);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The graph's context menu is a Slint menu like any other: Down moves its
/// highlight and Return runs the highlighted item.
#[test]
fn graph_context_menu_takes_the_menu_keys() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let point = node_point(&app, entity);
    open_context(&mut app, point);
    for _ in 0..2 {
        viewport::keys(&mut app, &[("ArrowDown", true), ("ArrowDown", false)]);
    }
    assert_eq!(
        super::super::menu_items::row_text(&app, entity, "graph-context", "duplicate", "class"),
        "current"
    );
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_double_click_and_space_open_the_palette_and_escape_restores_canvas_focus() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui::presentation_element_rect(
            &app.world,
            document,
            document.element_handle("graph-canvas").unwrap(),
        )
        .unwrap();
        [rect.x + rect.width.get() - 30.0, rect.y + 35.0]
    };
    let open = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        document.view().is_open_popup(
            document
                .resolve(document.element_handle("graph-create-popup").unwrap())
                .unwrap(),
        )
    };
    click_at(&mut app, point);
    click_at(&mut app, point);
    assert!(open(&app));
    assert_eq!(
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .documents()
            .iter()
            .find(|doc| doc.canvas == entity)
            .unwrap()
            .focused
            .get(),
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .element_handle("graph-create-filter")
    );
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(!open(&app));
    viewport::keys(&mut app, &[("Space", true), ("Space", false)]);
    assert!(open(&app));
    // Slint's popovers stay open when their window loses focus.
    window_focus(&mut app, false);
    settle(&mut app);
    assert!(open(&app));
    window_focus(&mut app, true);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(!open(&app));
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_enum_menu_edits_the_chosen_value_and_preserves_source_history() {
    let source = std::str::from_utf8(RICH).unwrap()
        .replace("[nodes.properties.factor]", "[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.a\"\n\n[nodes.properties.factor]")
        .replace("authored_size = [180.0, 120.0]", "authored_size = [180.0, 120.0]\n\n[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.b\"");
    let (_temp, mut app, thread, entity, source) = project_fixture_source(source.as_bytes());
    let before = std::fs::read(&source).unwrap();
    let field = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:mode"),
        "graph-property-enum",
    );
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let rect =
            acacia_ui::presentation_element_rect(&app.world, store.get(entity).unwrap(), field)
                .unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    // The field is a button, which takes no focus from a press, so the menu
    // gives focus back to the canvas that held it.
    let canvas = focus_canvas(&mut app, entity);
    click_at(&mut app, point);
    let enum_view = thread
        .handle()
        .with_services(|services| {
            services
                .graph_surface()
                .menu_view(&acacia_editor::dock::controller::DockWindow::Main)
        })
        .unwrap();
    assert!(enum_view.enum_open);
    assert_eq!(enum_view.enum_options.len(), 2);
    let first = item(
        &app,
        entity,
        "graph-enum-popup",
        "test.mode.a",
        "graph-enum-option",
    );
    let second = item(
        &app,
        entity,
        "graph-enum-popup",
        "test.mode.b",
        "graph-enum-option",
    );
    let focused = |app: &App| {
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .documents()
            .iter()
            .find(|doc| doc.canvas == entity)
            .unwrap()
            .focused
            .get()
    };
    assert_eq!(focused(&app), Some(first), "enum initial focus");
    viewport::keys(&mut app, &[("ArrowDown", true), ("ArrowDown", false)]);
    assert_eq!(focused(&app), Some(second), "enum arrow focus");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let state = thread.handle().read();
    let node = state
        .snapshot
        .graph_editor
        .as_ref()
        .unwrap()
        .document
        .nodes
        .iter()
        .find(|node| node.id.to_string() == SOURCE)
        .unwrap();
    assert_eq!(
        node.properties.get(&"mode".parse().unwrap()),
        Some(&acacia_graph::GraphValue::Enum(
            "test.mode.b".parse().unwrap()
        ))
    );
    click_at(&mut app, point);
    let second = item(
        &app,
        entity,
        "graph-enum-popup",
        "test.mode.b",
        "graph-enum-option",
    );
    assert_eq!(
        focused(&app),
        Some(second),
        "reopened enum selects its current value"
    );
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(
        focused(&app),
        Some(canvas),
        "enum dismissal gives focus back to the canvas it took it from"
    );
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn native_graph_enum_checks_the_current_value_and_restores_focus_on_dismissal() {
    let source = std::str::from_utf8(RICH).unwrap()
        .replace("[nodes.properties.factor]", "[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.a\"\n\n[nodes.properties.factor]")
        .replace("authored_size = [180.0, 120.0]", "authored_size = [180.0, 120.0]\n\n[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.b\"");
    let (_temp, mut app, thread, entity, source) = project_fixture_source(source.as_bytes());
    let before = std::fs::read(&source).unwrap();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    settle(&mut app);
    let field = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:mode"),
        "graph-property-enum",
    );
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let rect =
            acacia_ui::presentation_element_rect(&app.world, store.get(entity).unwrap(), field)
                .unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    // The field is a button, which takes no focus from a press, so the menu
    // gives focus back to the canvas that held it.
    let canvas = focus_canvas(&mut app, entity);
    for choose in [true, false] {
        click_at(&mut app, point);
        let request = app
            .world
            .resource_mut::<WindowMenus>()
            .take_context_requests()
            .pop()
            .unwrap();
        assert_eq!(request.menu.id, "graph-enum-popup");
        let selected = if choose { "test.mode.a" } else { "test.mode.b" };
        assert_eq!(request.menu.item(selected).unwrap().checked, Some(true));
        assert!(app.world.resource_mut::<WindowMenus>().finish_context(
            request.window,
            request.id,
            Ok(choose.then(|| "test.mode.b".into()))
        ));
        settle(&mut app);
        assert_eq!(
            app.world
                .resource::<acacia_ui::script::UiPresentationSnapshot>()
                .documents()
                .iter()
                .find(|document| document.canvas == entity)
                .unwrap()
                .focused
                .get(),
            Some(canvas)
        );
        let state = thread.handle().read();
        let node = state
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .iter()
            .find(|node| node.id.to_string() == SOURCE)
            .unwrap();
        assert_eq!(
            node.properties.get(&"mode".parse().unwrap()),
            Some(&acacia_graph::GraphValue::Enum(
                "test.mode.b".parse().unwrap()
            ))
        );
    }
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
