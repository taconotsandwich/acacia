use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{Entity, Vector2, WindowId};
use acacia_editor::dock::controller::{DockTab, DockWindow};
use acacia_editor_ui::dock::EditorDock;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};
use extension_shortcuts::WINDOW;

fn show_window(app: &mut App, thread: &SessionThread) {
    extension_shortcuts::install(app, thread, "F9");
    {
        let mut dock = app.world.resource_mut::<EditorDock>();
        let leaf = dock
            .frames
            .get_mut(&0)
            .unwrap()
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == "inspector")
            .unwrap();
        leaf.selected_panel = WINDOW.into();
        for tab in &mut leaf.tabs {
            tab.active = false;
        }
        leaf.tabs.push(DockTab {
            panel_id: WINDOW.into(),
            title: "Fixture".into(),
            short_title: "Fixture".into(),
            active: true,
        });
    }
    run_until_idle(app);
}

fn item(app: &App, entity: Entity, collection: &str, key: &str, id: &str) -> Entity {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, collection).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            id,
        )
        .unwrap()
}

fn focused(app: &App, entity: Entity) -> Option<Entity> {
    let store = app.world.resource::<UIDocumentStore>();
    if let Some(focused) = store.get(entity).and_then(|document| document.focused_node) {
        return Some(focused);
    }
    acacia_ui_mount::presentation::focus_paths(&app.world, &store)
        .into_iter()
        .find(|path| path.contains_canvas(entity))
        .map(|path| path.focused)
}

fn focus(app: &mut App, entity: Entity, element: Entity) {
    app.world
        .resource_scope::<UIDocumentStore, _>(|world, mut store| {
            acacia_ui_mount::try_presentation_focus(world, store.get_mut(entity).unwrap(), None, entity, element)
                .unwrap();
        })
        .unwrap();
    run_until_idle(app);
    assert_eq!(focused(app, entity), Some(element));
}

#[test]
fn window_shortcuts_follow_keyboard_focus_instead_of_the_last_press() {
    let (mut app, thread, entity) = service_fixture();
    show_window(&mut app, &thread);
    let point = extension_shortcuts::pane(&app, WINDOW);
    click_at(&mut app, point);
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 1);
    let world = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "world-input")
            .unwrap()
    };

    focus(&mut app, entity, world);
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);

    assert_eq!(
        notifications::toasts(&app, entity).len(),
        1,
        "the World View has the keyboard although the last press was in the extension window"
    );
    let window = item(&app, entity, "dock-extensions", WINDOW, "dock-extension");
    focus(&mut app, entity, window);
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 2);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn tab_navigation_updates_the_shortcut_window_context() {
    let (mut app, thread, entity) = service_fixture();
    show_window(&mut app, &thread);
    let window = item(&app, entity, "dock-extensions", WINDOW, "dock-extension");
    for _ in 0..48 {
        viewport::keys(&mut app, &[("Tab", true), ("Tab", false)]);
        if focused(&app, entity) == Some(window) {
            break;
        }
    }
    assert_eq!(
        focused(&app, entity),
        Some(window),
        "Tab must reach the window without a pointer press"
    );
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 1);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_focused_dock_tab_follows_its_selected_panel() {
    let (mut app, thread, entity) = service_fixture();
    show_window(&mut app, &thread);
    let tab = item(&app, entity, "dock-tabs", WINDOW, "dock-tab");
    focus(&mut app, entity, tab);
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 1);
    {
        let mut dock = app.world.resource_mut::<EditorDock>();
        let leaf = dock
            .frames
            .get_mut(&0)
            .unwrap()
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == WINDOW)
            .unwrap();
        leaf.selected_panel = "inspector".into();
        for tab in &mut leaf.tabs {
            tab.active = tab.panel_id == "inspector";
        }
    }
    run_until_idle(&mut app);
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 1);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_floating_window_uses_native_keyboard_focus_without_a_pointer_press() {
    let (mut app, thread, entity) = service_fixture();
    show_window(&mut app, &thread);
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
    {
        let mut dock = app.world.resource_mut::<EditorDock>();
        let mut frame = dock.frames.remove(&0).unwrap();
        frame.owner = DockWindow::Floating(WINDOW.into());
        frame.leaves.retain(|leaf| leaf.selected_panel == WINDOW);
        frame.leaves[0].tabs.retain(|tab| tab.panel_id == WINDOW);
        frame.splitters.clear();
        dock.frames.insert(window.value(), frame);
    }
    app.world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: window,
        kind: WindowEventKind::Focused(true),
    });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    viewport::keys_in(&mut app, window, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 1);
    app.world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: window,
        kind: WindowEventKind::Focused(false),
    });
    run_until_idle(&mut app);
    viewport::keys_in(&mut app, window, &[("F9", true), ("F9", false)]);
    assert_eq!(notifications::toasts(&app, entity).len(), 1);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn native_menu_accelerators_follow_the_focused_declared_binding() {
    use acacia_editor_host::managed_editor::{
        CommandDeclaration, EditorWindowDeclaration, ExtensionProvider, LoadedEditorDeclarations,
        ManagedEditorDeclarations, MenuItemDeclaration, ShortcutDeclaration, presentation::EditorDeclarationSnapshot,
    };
    use acacia_editor_ui::authoring::EditorAuthoring;
    use acacia_window::WindowMenus;

    let (mut app, thread, entity) = service_fixture();
    show_window(&mut app, &thread);
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        windows: vec![EditorWindowDeclaration {
                            id: WINDOW.into(),
                            title: "Fixture".into(),
                            category: "Test".into(),
                            default_dock_area: "Right".into(),
                            instances: Default::default(),
                            opens: vec![],
                        }],
                        commands: ["fixture.next", "fixture.global"]
                            .into_iter()
                            .map(|id| CommandDeclaration {
                                id: id.into(),
                                display_name: id.into(),
                                category: "Test".into(),
                                description: String::new(),
                            })
                            .collect(),
                        menu_items: vec![MenuItemDeclaration {
                            path: "Tests/Global".into(),
                            command_id: "fixture.global".into(),
                            order: 0,
                        }],
                        shortcuts: vec![
                            ShortcutDeclaration {
                                command_id: "fixture.next".into(),
                                shortcut: "F9".into(),
                                context: Some(WINDOW.into()),
                            },
                            ShortcutDeclaration {
                                command_id: "fixture.global".into(),
                                shortcut: "F9".into(),
                                context: None,
                            },
                        ],
                        ..Default::default()
                    },
                    ExtensionProvider::Linked,
                ))
                .unwrap();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(&mut app);
    let accelerator = |app: &App| {
        app.world
            .resource::<WindowMenus>()
            .get(PRIMARY_WINDOW_ID)
            .iter()
            .find_map(|menu| menu.item("managed:fixture.global"))
            .unwrap()
            .shortcut
            .clone()
    };
    assert!(accelerator(&app).is_some());
    let window = item(&app, entity, "dock-extensions", WINDOW, "dock-extension");
    focus(&mut app, entity, window);
    assert!(
        accelerator(&app).is_none(),
        "the native menu must yield to the window binding"
    );
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert!(
        notifications::toasts(&app, entity)
            .iter()
            .any(|toast| toast.0.contains("fixture.next"))
    );
    let world = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "world-input")
            .unwrap()
    };
    focus(&mut app, entity, world);
    assert!(accelerator(&app).is_some());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn mounted_child_control_focus_belongs_to_its_host_window_without_declared_child_records() {
    let (mut app, thread, entity) = service_fixture();
    show_window(&mut app, &thread);
    let window = item(&app, entity, "dock-extensions", WINDOW, "dock-extension");
    let document = acacia_loader::Handle::<acacia_node::NodeAsset>::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(
        &document,
        load_document(
            r#"<!DOCTYPE html><html><body>
        <div style="height: 2000px"></div><button id="deep">Focus</button>
        </body></html>"#
        )
    ));
    let child = app.world.spawn();
    app.world.add_component(
        child,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(1))
            .with_reference_resolution(Vector2::new(200.0, 200.0))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    acacia_ui_mount::set_canvas_mount(
        &mut app.world,
        child,
        Some(acacia_ui_mount::UICanvasMount::new(entity, window)),
    )
    .unwrap();
    run_until_idle(&mut app);
    let deep = {
        let store = app.world.resource::<UIDocumentStore>();
        store.get(child).unwrap().element_handle(&app.world, "deep").unwrap()
    };
    focus(&mut app, child, deep);
    assert_eq!(
        focused(&app, entity),
        Some(deep),
        "the host reports the actual focused child control"
    );
    viewport::keys(&mut app, &[("F9", true), ("F9", false)]);
    assert!(
        notifications::toasts(&app, entity)
            .iter()
            .any(|toast| toast.0.contains("fixture.next"))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
