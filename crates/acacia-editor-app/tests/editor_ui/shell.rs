use super::*;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

fn status_context(snapshot: &acacia_editor::state::EditorPanelSnapshot) -> String {
    let (label, detail, _, _) = acacia_editor::presentation::preview::world_viewport_context(snapshot);
    if detail.is_empty() {
        label
    } else {
        format!("{label} | {detail}")
    }
}

#[test]
fn main_window_frame_has_no_toolbar_row_between_menubar_and_dock() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = |id: &str| {
            acacia_ui_mount::presentation_element_rect(
                &app.world,
                document,
                document.element_handle(&app.world, id).unwrap(),
            )
            .unwrap()
        };
        assert!(document.element_handle(&app.world, "project-name").is_none());
        let top_bar = rect("top-bar");
        assert_eq!(
            (top_bar.x, top_bar.y, top_bar.width.get(), top_bar.height.get()),
            (0.0, 0.0, 1280.0, 36.0)
        );
        let file = rect("menu-file-open");
        assert_eq!((file.y, file.height.get()), (6.0, 24.0));
        let edit = rect("menu-edit-open");
        assert_eq!(
            (edit.x, edit.y, edit.height.get()),
            (file.x + file.width.get() + 2.0, 6.0, 24.0)
        );
        let dock = rect("dock-area");
        assert_eq!(
            (dock.x, dock.y, dock.width.get(), dock.y + dock.height.get()),
            (4.0, 40.0, 1272.0, 694.0)
        );
        let status = rect("status");
        assert_eq!((status.y, status.height.get()), (698.0, 22.0));
        let mode = document.element_handle(&app.world, "status-mode").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, mode).unwrap(),
            "EDIT"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn project_switcher_opens_menu_and_routes_return_to_launcher() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    let trigger = menus::point(&app, entity, "project-switcher", None);
    click_at(&mut app, trigger);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let switcher = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "project-switcher").unwrap(),
        )
        .unwrap();
        let menu = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "project-switcher-menu").unwrap(),
        )
        .unwrap();
        let popup = document
            .resolve(
                &app.world,
                document.element_handle(&app.world, "project-switcher-menu").unwrap(),
            )
            .unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        assert!(views.tree(document).is_open_popup(popup));
        assert_eq!((menu.x, menu.y), (switcher.x, switcher.y + switcher.height.get()));
    }
    let back = menus::point(&app, entity, "project-switcher-menu", Some("return-to-launcher"));
    click_at(&mut app, back);
    let platform = app.world.resource::<acacia_editor_ui::platform::EditorPlatform>();
    assert!(matches!(
        platform.requests.as_slice(),
        [acacia_editor_ui::platform::PlatformRequest::ReturnToLauncher]
    ));
    drop(platform);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn project_switcher_opens_native_menu_when_host_menus_are_native() {
    use acacia_window::{WindowMenuEntry, WindowMenus};

    let (mut app, thread, entity) = fixture();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);

    let trigger = menus::point(&app, entity, "project-switcher", None);
    let switcher = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "project-switcher").unwrap(),
        )
        .unwrap()
    };
    click_at(&mut app, trigger);

    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let popup = document
            .resolve(
                &app.world,
                document.element_handle(&app.world, "project-switcher-menu").unwrap(),
            )
            .unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        assert!(!views.tree(document).is_open_popup(popup));
    }

    let requests = app.world.resource_mut::<WindowMenus>().take_context_requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.window, PRIMARY_WINDOW_ID);
    assert_eq!(request.menu.id, "project-switcher-menu");
    assert_eq!(
        request.position,
        [switcher.x as f64, (switcher.y + switcher.height.get()) as f64]
    );
    let ids: Vec<&str> = request
        .menu
        .entries
        .iter()
        .filter_map(|entry| match entry {
            WindowMenuEntry::Item(item) => Some(item.id.as_str()),
            _ => None,
        })
        .collect();
    assert!(ids.contains(&"new-project"));
    assert!(ids.contains(&"open-project"));
    assert!(ids.contains(&"return-to-launcher"));

    assert!(app.world.resource_mut::<WindowMenus>().finish_context(
        PRIMARY_WINDOW_ID,
        request.id,
        Ok(Some("return-to-launcher".into())),
    ));
    run_until_idle(&mut app);

    let platform = app.world.resource::<acacia_editor_ui::platform::EditorPlatform>();
    assert!(matches!(
        platform.requests.as_slice(),
        [acacia_editor_ui::platform::PlatformRequest::ReturnToLauncher]
    ));
    drop(platform);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Fluent's menu bar shows an item's menu at the item's x and the bar's
/// height, so the menu hangs flush under its item.
#[test]
fn a_bar_menu_opens_flush_under_its_item() {
    let (mut app, thread, entity) = fixture();
    menus::open(&mut app, entity, "menu-edit");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = |id: &str| {
            acacia_ui_mount::presentation_element_rect(
                &app.world,
                document,
                document.element_handle(&app.world, id).unwrap(),
            )
            .unwrap()
        };
        let title = rect("menu-edit-open");
        let menu = rect("menu-edit");
        assert_eq!((menu.x, menu.y), (title.x, title.y + title.height.get()));
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn document_reload_rebinds_surfaces_and_session_presentation() {
    let (mut app, thread, entity) = fixture();
    let (instance, generation, old_surface) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        (
            document.document_instance(),
            document.generation(),
            document.element_handle(&app.world, "world-surface").unwrap(),
        )
    };
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document_id_handle()
        .clone();
    assert!(acacia_loader::engine::handle_reload_with(&handle, edited_document()));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    for _ in 0..6 {
        app.update();
    }
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(document.document_instance(), instance);
        assert_ne!(document.generation(), generation);
        let surface = document.element_handle(&app.world, "world-surface").unwrap();
        assert_ne!(surface, old_surface);
        let surfaces = app.world.resource::<acacia_editor_ui::surfaces::EditorSurfaces>();
        assert!(surfaces.targets.iter().any(|target| target.element == surface));
        assert!(!surfaces.targets.iter().any(|target| target.element == old_surface));
        let context = document.element_handle(&app.world, "status-context").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, context).unwrap(),
            status_context(&thread.handle().read().snapshot)
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn authored_editor_mounts_and_tracks_the_session() {
    let (mut app, thread, entity) = fixture();
    let snapshot = thread.handle().read();
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let context = document.element_handle(&app.world, "status-context").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, context).unwrap(),
            status_context(&snapshot.snapshot)
        );
        assert!(document.element_handle(&app.world, "hierarchy").is_some());
    }
    {
        let store = app.world.resources().borrow::<UIDocumentStore>().unwrap();
        let document = store.get(entity).unwrap();
        let undo = document.element_handle(&app.world, "menu-edit-open").unwrap();
        let node = document.resolve(&app.world, undo).unwrap();
        let mut source = acacia_ui_mount::UIActionSource::new(&app.world, document, node);
        source.authored_id.clear();
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(stream.push_mounted(
            &app.world,
            document,
            entity,
            source,
            acacia_core::WindowId::PRIMARY,
            acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
            acacia_ui_api::UIActionModifiers::NONE,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
                acacia_ui_api::UIActionCommand {
                    action: acacia_ui_api::UIActionId::from_name("--undo"),
                    argument: None,
                }
            )),
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    app.update();
    app.update();
    assert_eq!(thread.handle().read().snapshot.active_tool.as_str(), "select");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn panel_text_follows_the_editor_type_scale() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        for (selector, size) in [
            ("#menu-file-open", 12.0),
            ("#menu-file .menu-label", 12.0),
            ("#hierarchy-filter", 12.0),
            ("#game-profile", 11.0),
            ("#game-camera-status", 11.0),
            ("#game-empty", 12.0),
            ("#asset-filter", 12.0),
            ("#structure-filter", 12.0),
            ("#preview-source", 11.0),
            ("#graph-zoom-label", 11.0),
            ("#build-panel .build-label", 12.0),
            ("#inspector-name", 12.0),
            ("#picker-filter", 11.0),
            ("#component-filter", 12.0),
            ("#console-command", 12.0),
            ("#tasks-panel > .empty-state", 12.0),
            (".debugger-columns > .debugger-scope", 11.0),
            ("#profiler-status", 11.0),
            (".timeline-toolbar > label", 12.0),
            ("#animation-key-duration", 11.0),
            ("#status-selection", 11.0),
        ] {
            let node = document.query_selector(&app.world, selector).unwrap();
            assert_eq!(document.style(&app.world, node).font_size, size, "{selector}");
        }
        let tab = document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "dock-tabs").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text("log".into()),
                "dock-tab",
            )
            .unwrap();
        assert_eq!(
            document
                .style(&app.world, document.resolve(&app.world, tab).unwrap())
                .font_size,
            11.0
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn editor_shell_surfaces_use_borderless_tokens_without_legacy_grays() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        let view = views.tree(document);
        let assert_bg = |selector: &str, token: acacia_editor_theme::Rgba8| {
            let node = view.query_selector(selector).unwrap();
            let color = view.style(node).background_color;
            let expected = [
                f32::from(token.red) / 255.0,
                f32::from(token.green) / 255.0,
                f32::from(token.blue) / 255.0,
                1.0,
            ];
            let actual = [color.r(), color.g(), color.b(), color.a()];
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(channel, want)| (channel - want).abs() < 0.002),
                "{selector}: expected {expected:?}, got {actual:?}"
            );
            node
        };
        assert_bg(".panel", acacia_editor_theme::PANEL_BG);
        let dock_leaf = assert_bg(".dock-leaf", acacia_editor_theme::PANEL_BG);
        assert_eq!(
            view.style(dock_leaf).border_width.top.resolve(0.0),
            0.0,
            ".dock-leaf border must be zero"
        );
        assert_bg(".menu-bar", acacia_editor_theme::HEADER_BG);
        assert_bg(".status", acacia_editor_theme::STATUS_BG);
        let legacy: [[u8; 3]; 5] = [
            [0x0a, 0x0a, 0x0a],
            [0x11, 0x11, 0x11],
            [0x34, 0x34, 0x34],
            [0x50, 0x50, 0x50],
            [0x00, 0x78, 0xd4],
        ];
        for node in view.pre_order() {
            let style = view.style(node);
            let mut paints = Vec::new();
            if style.background_color.a() > 0.0 {
                paints.push(("background", style.background_color));
            }
            if style.border_width.top.resolve(0.0) > 0.0 && style.border_color.top.a() > 0.0 {
                paints.push(("border", style.border_color.top));
            }
            for (kind, color) in paints {
                for rgb in legacy {
                    let expected = rgb.map(|c| f32::from(c) / 255.0);
                    let matches = [color.r(), color.g(), color.b()]
                        .iter()
                        .zip(expected)
                        .all(|(channel, want)| (channel - want).abs() < 0.002);
                    assert!(!matches, "node {node:?} {kind} retained legacy color {rgb:02x?}");
                }
            }
        }
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
