use super::*;
use acacia_graph_editor::graph_surface::GraphSurfaceState;
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::snapshot::GraphSnapshot;
use acacia_window::{WindowInputFrames, WindowMenus};

fn node_point(app: &App, entity: acacia_core::Entity) -> [f32; 2] {
    let node = item(app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let store = app.world.resource::<UIDocumentStore>();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), node).unwrap();
    [rect.x + 40.0, rect.y + 12.0]
}

pub(super) fn open_context(app: &mut App, point: [f32; 2]) {
    for buttons in [&["RightButton"][..], &[][..]] {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
        app.update();
    }
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(app);
}

pub(super) fn context_command(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let command = item(app, entity, "graph-context", key, "menu-command");
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), command).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(app, point);
}

#[test]
fn native_graph_menu_preserves_its_target_when_the_authored_popup_closes() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);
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
    app.world
        .resource_mut::<WindowMenus>()
        .finish_context(request.window, request.id, Ok(Some("duplicate".into())));
    run_until_idle(&mut app);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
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
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.1")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    app.world
        .resource_mut::<WindowMenus>()
        .finish_context(request.window, request.id, Ok(Some("delete".into())));
    run_until_idle(&mut app);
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
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "undo", false)
    );
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let point = node_point(&app, entity);
    click_at(&mut app, point);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "copy", false)
    );
    run_until_idle(&mut app);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "paste", false)
    );
    run_until_idle(&mut app);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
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
    assert!(
        thread
            .handle()
            .with_session(|session| session.graphs().has_graph_clipboard())
            .unwrap()
    );
    assert_eq!(std::fs::read(&source).unwrap(), before);
    open_context(&mut app, point);
    context_command(&mut app, entity, "duplicate");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let point = node_point(&app, entity);
    open_context(&mut app, point);
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.1")
                .0
        })
        .unwrap();
    let external = std::fs::read(&source).unwrap();
    run_until_idle(&mut app);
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
            .graph_panel()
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
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "graph-canvas").unwrap(),
        )
        .unwrap();
        [rect.x + rect.width.get() - 30.0, rect.y + 35.0]
    };
    let open = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        let popup = document.element_handle(&app.world, "graph-create-popup").unwrap();
        views
            .tree(document)
            .is_open_popup(document.resolve(&app.world, popup).unwrap())
    };
    click_at(&mut app, point);
    click_at(&mut app, point);
    assert!(open(&app));
    assert_eq!(
        app.world
            .resource::<acacia_ui_script::UIPresentationSnapshot>()
            .documents()
            .iter()
            .find(|doc| doc.canvas == entity)
            .unwrap()
            .focused
            .get(),
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "graph-create-filter")
    );
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(!open(&app));
    viewport::keys(&mut app, &[("Space", true), ("Space", false)]);
    assert!(open(&app));
    // Slint's popovers stay open when their window loses focus.
    window_focus(&mut app, false);
    run_until_idle(&mut app);
    assert!(open(&app));
    window_focus(&mut app, true);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(!open(&app));
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn menu_view(thread: &SessionThread) -> acacia_graph_editor::graph_surface::GraphMenuView {
    thread
        .handle()
        .with_services(|services| {
            services
                .domain::<GraphSurfaceState>()
                .menu_view(&acacia_editor::dock::controller::DockWindow::Main)
        })
        .unwrap()
}

/// `create.slint` (70-78) steps the create highlight on every `KeyPressed`,
/// auto-repeats included: a held Down moves it once per press, in its own
/// frame or in later ones, and Return creates the row it reached.
#[test]
fn a_held_down_steps_the_create_highlight_once_per_press() {
    // The palette offers each kind the graph holds: three more make five.
    let extra = ["mix", "scale", "clamp"]
        .iter()
        .enumerate()
        .map(|(index, name)| {
            format!(
                "[[nodes]]\nid = \"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa{index}\"\n\
                 kind = \"acacia.test.node.{name}\"\nkind_version = 1\n\
                 position = [{}.0, 400.0]\n\n",
                10 + 200 * index
            )
        })
        .collect::<String>();
    let source = std::str::from_utf8(RICH)
        .unwrap()
        .replace("[[edges]]", &format!("{extra}[[edges]]"));
    let (_temp, mut app, thread, entity, source) = project_fixture_source(source.as_bytes());
    let before = std::fs::read(&source).unwrap();
    focus_canvas(&mut app, entity);
    viewport::keys(&mut app, &[("Space", true), ("Space", false)]);
    let view = menu_view(&thread);
    assert!(view.create_open);
    assert_eq!(view.rows.len(), 5);
    assert_eq!(view.highlight, 0);
    let down = ("ArrowDown", true);
    viewport::keys(&mut app, &[down, down]);
    viewport::keys(&mut app, &[down]);
    viewport::keys(&mut app, &[("ArrowDown", false)]);
    assert_eq!(menu_view(&thread).highlight, 3);
    let kind = view.rows[3].kind.clone();
    let count = |thread: &SessionThread| {
        let snapshot = thread.handle().read().snapshot;
        let nodes = &snapshot.graph_panel().graph_editor.as_ref().unwrap().document.nodes;
        let of_kind = nodes.iter().filter(|node| node.kind.key.as_str() == kind).count();
        (nodes.len(), of_kind)
    };
    assert_eq!(count(&thread), (5, 1));
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(count(&thread), (6, 2));
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn toasts(app: &App, entity: acacia_core::Entity) -> usize {
    let store = app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_collection(
        store.get(entity).unwrap(),
        acacia_ui_api::UICollectionId::from_name("notifications"),
    )
    .map_or(0, |rows| rows.len())
}

fn nodes(thread: &SessionThread) -> usize {
    let snapshot = thread.handle().read().snapshot;
    snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .document
        .nodes
        .len()
}

/// `graph.slint`'s canvas deletes on every `KeyPressed` (426-429), but its
/// repeats find nothing left and Slint drops the command's result, so a
/// held Delete deletes once and says nothing: the canvas keeps to edges.
#[test]
fn a_held_delete_deletes_once_and_posts_nothing() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let point = node_point(&app, entity);
    click_at(&mut app, point);
    let count = nodes(&thread);
    viewport::keys(&mut app, &[("Delete", true)]);
    assert_eq!(nodes(&thread), count - 1);
    let posted = toasts(&app, entity);
    viewport::keys(&mut app, &[("Delete", true)]);
    viewport::keys(&mut app, &[("Delete", true), ("Delete", false)]);
    assert_eq!(nodes(&thread), count - 1);
    assert_eq!(toasts(&app, entity), posted, "a repeat posts nothing");
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The canvas hands every Delete to `graph-delete-selection` (`graph.slint`
/// 426-429), which drops the command's result (`graph_actions.rs` 107-118):
/// a Delete with nothing selected does nothing and says nothing.
#[test]
fn a_delete_with_nothing_selected_posts_nothing() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    let point = node_point(&app, entity);
    click_at(&mut app, point);
    let all = nodes(&thread);
    viewport::keys(&mut app, &[("Delete", true), ("Delete", false)]);
    let count = nodes(&thread);
    assert_eq!(count, all - 1, "the first Delete takes the selected node");
    let posted = toasts(&app, entity);
    viewport::keys(&mut app, &[("Delete", true), ("Delete", false)]);
    assert_eq!(nodes(&thread), count);
    assert_eq!(toasts(&app, entity), posted, "an empty selection posts nothing");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_enum_menu_edits_the_chosen_value_and_preserves_source_history() {
    let source = std::str::from_utf8(RICH)
        .unwrap()
        .replace(
            "[nodes.properties.factor]",
            "[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.a\"\n\n[nodes.properties.factor]",
        )
        .replace(
            "authored_size = [180.0, 120.0]",
            "authored_size = [180.0, 120.0]\n\n[nodes.properties.mode]\nkind = \"enum\"\nvalue = \"test.mode.b\"",
        );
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
        let store = app.world.resource::<UIDocumentStore>();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), field).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    // The field is a button, which takes no focus from a press, so the menu
    // gives focus back to the canvas that held it.
    let canvas = focus_canvas(&mut app, entity);
    click_at(&mut app, point);
    let enum_view = thread
        .handle()
        .with_services(|services| {
            services
                .domain::<GraphSurfaceState>()
                .menu_view(&acacia_editor::dock::controller::DockWindow::Main)
        })
        .unwrap();
    assert!(enum_view.enum_open);
    assert_eq!(enum_view.enum_options.len(), 2);
    let first = item(&app, entity, "graph-enum-popup", "test.mode.a", "graph-enum-option");
    let second = item(&app, entity, "graph-enum-popup", "test.mode.b", "graph-enum-option");
    let focused = |app: &App| {
        app.world
            .resource::<acacia_ui_script::UIPresentationSnapshot>()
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
        .graph_panel()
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
        Some(&acacia_graph::GraphValue::Enum("test.mode.b".parse().unwrap()))
    );
    click_at(&mut app, point);
    let second = item(&app, entity, "graph-enum-popup", "test.mode.b", "graph-enum-option");
    assert_eq!(focused(&app), Some(second), "reopened enum selects its current value");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(
        focused(&app),
        Some(canvas),
        "enum dismissal gives focus back to the canvas it took it from"
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_context_menu_paste_subtracts_negative_pan_when_mapping_to_surface() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);
    let point = node_point(&app, entity);
    click_at(&mut app, point);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "copy", false)
    );
    run_until_idle(&mut app);
    let target = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "graph-canvas").unwrap(),
        )
        .unwrap();
        [rect.x + 300.0, rect.y + 50.0]
    };
    open_context(&mut app, target);
    let request = app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    let before_ids: Vec<_> = thread
        .handle()
        .read()
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .document
        .nodes
        .iter()
        .map(|node| node.id)
        .collect();
    app.world
        .resource_mut::<WindowMenus>()
        .finish_context(request.window, request.id, Ok(Some("paste".into())));
    run_until_idle(&mut app);
    let state = thread.handle().read();
    let nodes = &state
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .document
        .nodes;
    assert_eq!(nodes.len(), 3);
    let pasted = nodes.iter().find(|node| !before_ids.contains(&node.id)).unwrap();
    // With pan = [-200, -200], local_y = 50 maps to surface_y = 250, doc_y = 250 + (-240) = +10;
    // replacing `-` with `+` yields 50 + (-200) = -150 -> doc_y = -390.
    assert!(pasted.position[1] > -100.0, "pasted={pasted:?}");
    drop(state);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
