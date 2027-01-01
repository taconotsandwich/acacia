use super::*;
use acacia_ui_mount::UISelectionKey;
use acacia_window::WindowMenus;

pub(super) fn point(app: &App, entity: acacia_core::Entity, popup: &str, item: Option<&str>) -> [f32; 2] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(&app.world, popup).unwrap();
    let element = item
        .map(|key| {
            document
                .collection_item_handle(&app.world, element, &UISelectionKey::Text(key.into()), "menu-command")
                .unwrap()
        })
        .unwrap_or(element);
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
}

pub(super) fn open(app: &mut App, entity: acacia_core::Entity, name: &str) {
    let point = point(app, entity, &format!("{name}-open"), None);
    click_at(app, point);
}

#[test]
fn file_menu_opens_and_exit_uses_the_native_document_workflow() {
    let (mut app, thread, entity) = fixture();
    open(&mut app, entity, "menu-file");
    let exit = point(&app, entity, "menu-file", Some("quit"));
    click_at(&mut app, exit);
    let platform = app.world.resource::<acacia_editor_ui::platform::EditorPlatform>();
    assert!(matches!(
        platform.requests.as_slice(),
        [acacia_editor_ui::platform::PlatformRequest::Document(
            acacia_editor_host::document_workflow::DocumentIntent::Quit
        )]
    ));
    drop(platform);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let popup = document
        .resolve(&app.world, document.element_handle(&app.world, "menu-file").unwrap())
        .unwrap();
    assert!(
        !acacia_ui_mount::UIWorldViews::new(&app.world)
            .tree(document)
            .is_open_popup(popup)
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A press and its release that reach one frame together still open the
/// menu, as a quick click on a busy first frame does.
#[test]
fn a_click_inside_one_frame_opens_its_menu() {
    for leave in [false, true] {
        quick_click(leave);
    }
}

fn quick_click(leave: bool) {
    let (mut app, thread, entity) = fixture();
    let title = point(&app, entity, "menu-file-open", None);
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, title, &["LeftButton"]);
    frames.drive_pointer(PRIMARY_WINDOW_ID, title, &[]);
    if leave {
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::PointerLeft {
                pointer: acacia_input::PointerId::MOUSE,
                ends_press: false,
            },
        });
    }
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let popup = document
        .resolve(&app.world, document.element_handle(&app.world, "menu-file").unwrap())
        .unwrap();
    assert!(
        acacia_ui_mount::UIWorldViews::new(&app.world)
            .tree(document)
            .is_open_popup(popup),
        "leave {leave}"
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Leaving the window after a click keeps the menu up.
#[test]
fn leaving_the_window_keeps_the_menu_open() {
    let (mut app, thread, entity) = fixture();
    open(&mut app, entity, "menu-file");
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::PointerLeft {
            pointer: acacia_input::PointerId::MOUSE,
            ends_press: false,
        },
    });
    app.update();
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let popup = document
        .resolve(&app.world, document.element_handle(&app.world, "menu-file").unwrap())
        .unwrap();
    assert!(
        acacia_ui_mount::UIWorldViews::new(&app.world)
            .tree(document)
            .is_open_popup(popup)
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_submenu_opens_beside_its_row_and_closes_with_its_owner() {
    let (mut app, thread, entity) = fixture();
    open(&mut app, entity, "menu-file");
    let source = point(&app, entity, "menu-file", Some("submenu:menu-world"));
    click_at(&mut app, source);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let popup = document.element_handle(&app.world, "menu-world").unwrap();
        assert!(
            acacia_ui_mount::UIWorldViews::new(&app.world)
                .tree(document)
                .is_open_popup(document.resolve(&app.world, popup).unwrap())
        );
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, popup).unwrap();
        assert!(rect.x > source[0]);
    }
    // Below the File menu and beside its World submenu: away from both.
    click_at(&mut app, [1100.0, 600.0]);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        let view = views.tree(document);
        for name in ["menu-file", "menu-world"] {
            let popup = document
                .resolve(&app.world, document.element_handle(&app.world, name).unwrap())
                .unwrap();
            assert!(!view.is_open_popup(popup));
        }
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn native_and_authored_menu_actions_share_undo_history() {
    let (mut app, thread, entity) = fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    thread.handle().command(|session| session.create_node()).unwrap();
    run_until_idle(&mut app);
    let count = thread.handle().read().snapshot.nodes.len();
    open(&mut app, entity, "menu-edit");
    let duplicate = point(&app, entity, "menu-edit", Some("duplicate"));
    click_at(&mut app, duplicate);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), count + 1);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "undo", false)
    );
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), count);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .take_actions(PRIMARY_WINDOW_ID)
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn opening_a_menu_keeps_text_commands_out_of_document_history() {
    let (mut app, thread, entity) = fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    thread.handle().command(|session| session.create_node()).unwrap();
    run_until_idle(&mut app);
    let count = thread.handle().read().snapshot.nodes.len();
    let filter = point(&app, entity, "hierarchy-filter", None);
    click_at(&mut app, filter);
    // The menu's commands belong to the text context that opened it until the
    // popup is dismissed, even once the popup takes native focus.
    open(&mut app, entity, "menu-edit");
    let undo = point(&app, entity, "menu-edit", Some("undo"));
    click_at(&mut app, undo);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), count);
    // The menu offers no Undo to the filter, so the press left it open.
    assert!(menu_keys::is_open(&app, entity, "menu-edit"));
    // Escape closes it and gives the filter its focus back, and Tab moves that
    // on to the World View, which takes no text.
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    viewport::keys(&mut app, &[("Tab", true), ("Tab", false)]);
    open(&mut app, entity, "menu-edit");
    let undo = point(&app, entity, "menu-edit", Some("undo"));
    click_at(&mut app, undo);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), count - 1);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Present the document as the window `panel` floats in.
pub(super) fn float(app: &mut App, entity: acacia_core::Entity, panel: &str) -> acacia_core::WindowId {
    use acacia_editor::dock::controller::DockWindow;
    use acacia_editor_ui::dock::EditorDock;

    let window = acacia_core::engine::window_id_from_raw(7);
    app.world.resource_mut::<Windows>().states.insert(
        window,
        WindowState {
            id: window,
            width: 520,
            height: 620,
            ..Default::default()
        },
    );
    app.world
        .get_component_mut::<UICanvas>(entity)
        .unwrap()
        .set_target_window(window);
    let mut frame = app.world.resource_mut::<EditorDock>().frames.remove(&0).unwrap();
    frame.owner = DockWindow::Floating(panel.into());
    frame
        .leaves
        .retain(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel));
    let leaf = &mut frame.leaves[0];
    leaf.tabs.retain(|tab| tab.panel_id == panel);
    leaf.selected_panel = panel.into();
    (leaf.x, leaf.y, leaf.w, leaf.h) = (0.0, 0.0, 520.0, 620.0);
    frame.splitters.clear();
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .insert(window.value(), frame);
    run_until_idle(app);
    run_until_idle(app);
    window
}

#[test]
fn a_floating_panel_window_shows_no_menu_bar_but_keeps_its_menus() {
    let (mut app, thread, entity) = fixture();
    let menu_bar_shown = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let button = document.element_handle(&app.world, "menu-file-open").unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, button)
            .is_ok_and(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
    };
    assert!(menu_bar_shown(&app), "the main window shows the menu bar");

    let window = float(&mut app, entity, "inspector");

    assert!(
        !menu_bar_shown(&app),
        "a floating panel window has no menu bar of its own"
    );
    assert!(
        !app.world.resource::<WindowMenus>().get(window).is_empty(),
        "its menus stay, so their shortcuts still work in it"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn quit_appears_once_in_application_menu_when_native_and_in_file_menu_otherwise() {
    fn count_quit(menu: &acacia_window::WindowMenu) -> usize {
        menu.entries
            .iter()
            .map(|entry| match entry {
                acacia_window::WindowMenuEntry::Item(item) => usize::from(item.id == "quit"),
                acacia_window::WindowMenuEntry::Menu(submenu) => count_quit(submenu),
                _ => 0,
            })
            .sum()
    }

    let (mut app, thread, _entity) = fixture();
    run_until_idle(&mut app);

    // Non-native menu bar places Quit in File and omits the macOS application menu.
    {
        let window_menus = app.world.resource::<WindowMenus>();
        let menus = window_menus.get(PRIMARY_WINDOW_ID);
        assert!(menus.iter().all(|menu| menu.id != "menu-application"));
        let file = menus.iter().find(|menu| menu.id == "menu-file").unwrap();
        assert!(file.item("quit").is_some());
        assert_eq!(menus.iter().map(count_quit).sum::<usize>(), 1);
    }

    // Native macOS menu bar places Quit in the Acacia application menu and omits it from File.
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);
    {
        let window_menus = app.world.resource::<WindowMenus>();
        let menus = window_menus.get(PRIMARY_WINDOW_ID);
        let app_menu = menus.iter().find(|menu| menu.id == "menu-application").unwrap();
        let file = menus.iter().find(|menu| menu.id == "menu-file").unwrap();
        assert_eq!(app_menu.label, "Acacia");
        assert!(app_menu.item("quit").is_some());
        assert!(file.item("quit").is_none());
        assert_eq!(menus.iter().map(count_quit).sum::<usize>(), 1);
    }

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
