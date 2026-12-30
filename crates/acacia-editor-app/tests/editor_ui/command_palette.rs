use super::*;
use acacia_editor_ui::dock::{DockAction, EditorDock};

fn is_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let dialog = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "command-palette-dialog").unwrap(),
        )
        .unwrap();
    acacia_ui_mount::UIWorldViews::new(&app.world)
        .tree(document)
        .is_open_popup(dialog)
}

fn input_source(app: &App, entity: acacia_core::Entity) -> acacia_ui_mount::UIActionSource {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let input = document.element_handle(&app.world, "command-palette-input").unwrap();
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, input).unwrap())
}

fn selected_key(app: &App, entity: acacia_core::Entity) -> Option<String> {
    activity::rows(app, entity, "command-palette-results")
        .into_iter()
        .find(|row| {
            row.field(acacia_ui_api::UICollectionFieldId::from_name("palette-state"))
                .and_then(acacia_ui_mount::UIBindingValue::as_text)
                == Some("selected")
        })
        .map(|row| format!("{:?}", row.key))
}

#[test]
fn command_palette_opens_via_trigger_and_shortcut_and_dismisses_cleanly() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    assert!(!is_open(&app, entity));

    let trigger = menus::point(&app, entity, "command-palette-trigger", None);
    click_at(&mut app, trigger);
    assert!(is_open(&app, entity));
    let input = input_source(&app, entity);
    assert_eq!(menu_keys::focused(&app, entity), Some(input.node));

    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(!is_open(&app, entity));

    viewport::keys(
        &mut app,
        &[
            ("ControlLeft", true),
            ("KeyK", true),
            ("KeyK", false),
            ("ControlLeft", false),
        ],
    );
    assert!(is_open(&app, entity));
    let dialog = asset_browser::rect(&app, entity, "command-palette-dialog", None);
    click_at(&mut app, [(dialog.x * 0.5).max(8.0), dialog.y + 8.0]);
    assert!(!is_open(&app, entity));

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn command_palette_filters_ranks_and_activates_panels_nodes_and_commands() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let first = session.snapshot().selected_node_id;
            assert!(session.rename_node(&first, "BeaconAnchor").is_success());
            assert!(session.create_node().is_success());
            let second = session.snapshot().selected_node_id;
            assert!(session.rename_node(&second, "CameraRig").is_success());
            (first, second)
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, second);

    let trigger = menus::point(&app, entity, "command-palette-trigger", None);
    click_at(&mut app, trigger);
    let source = input_source(&app, entity);
    type_field(&mut app, entity, &source, "BeaconAnchor");
    assert_eq!(
        selected_key(&app, entity),
        Some(format!(
            "{:?}",
            acacia_ui_mount::UISelectionKey::Text(format!("node:{first}"))
        ))
    );
    submit_field(&mut app, entity, source);
    assert!(!is_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.selected_node_id, first);

    viewport::keys(
        &mut app,
        &[
            ("ControlLeft", true),
            ("KeyK", true),
            ("KeyK", false),
            ("ControlLeft", false),
        ],
    );
    assert!(is_open(&app, entity));
    let initial = selected_key(&app, entity);
    viewport::keys(&mut app, &[("ArrowDown", true), ("ArrowDown", false)]);
    assert_ne!(selected_key(&app, entity), initial);
    viewport::keys(&mut app, &[("ArrowUp", true), ("ArrowUp", false)]);
    assert_eq!(selected_key(&app, entity), initial);

    let source = input_source(&app, entity);
    type_field(&mut app, entity, &source, "Game View");
    let _ = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    submit_field(&mut app, entity, source);
    assert!(!is_open(&app, entity));
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert!(
        requests
            .iter()
            .any(|request| matches!(&request.action, DockAction::Select(panel) if panel == "game-view")),
        "expected DockAction::Select(game-view) among {} requests",
        requests.len()
    );

    click_at(&mut app, trigger);
    let source = input_source(&app, entity);
    type_field(&mut app, entity, &source, "unmatched_palette_query_xyz");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(
            !acacia_ui_mount::presentation_hidden(
                &app.world,
                document,
                document.element_handle(&app.world, "command-palette-empty").unwrap(),
            )
            .unwrap()
        );
        assert!(
            acacia_ui_mount::presentation_hidden(
                &app.world,
                document,
                document.element_handle(&app.world, "command-palette-results").unwrap(),
            )
            .unwrap()
        );
    }
    type_field(&mut app, entity, &source, "Project Settings");
    let row = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let list = document.element_handle(&app.world, "command-palette-results").unwrap();
        let entry = document
            .collection_item_handle(
                &app.world,
                list,
                &acacia_ui_mount::UISelectionKey::Text("cmd:project-settings".into()),
                "command-palette-row",
            )
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, entry).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, row);
    assert!(!is_open(&app, entity));
    assert!(
        !thread.handle().read().snapshot.selected_asset_id.is_empty()
            || thread.handle().read().snapshot.selected_node_id.is_empty(),
        "activating Project Settings clears world node selection"
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn command_palette_finds_nodes_the_hierarchy_filter_hides() {
    let (mut app, thread, entity) = fixture();
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let node = session.snapshot().selected_node_id;
            assert!(session.rename_node(&node, "BeaconAnchor").is_success());
            session.presentation_mut().hierarchy.filter = String::from("no-node-matches-this");
            node
        })
        .unwrap();
    run_until_idle(&mut app);

    let trigger = menus::point(&app, entity, "command-palette-trigger", None);
    click_at(&mut app, trigger);
    let source = input_source(&app, entity);
    type_field(&mut app, entity, &source, "BeaconAnchor");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let list = document.element_handle(&app.world, "command-palette-results").unwrap();
        assert!(
            document
                .collection_item_handle(
                    &app.world,
                    list,
                    &acacia_ui_mount::UISelectionKey::Text(format!("node:{node}")),
                    "command-palette-row",
                )
                .is_some()
        );
    }

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn command_palette_finds_nodes_under_a_collapsed_parent() {
    let (mut app, thread, entity) = fixture();
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let parent = session.snapshot().selected_node_id;
            assert!(session.rename_node(&parent, "RigParent").is_success());
            // A node created while another is selected is created under it.
            assert!(session.create_node().is_success());
            let node = session.snapshot().selected_node_id;
            assert!(session.rename_node(&node, "BeaconAnchor").is_success());
            session.presentation_mut().hierarchy.toggle(&parent);
            let rows = acacia_editor::presentation::hierarchy::world_hierarchy_rows(&session.snapshot());
            assert!(rows.iter().any(|row| row.id == parent), "the parent keeps its row");
            assert!(
                !rows.iter().any(|row| row.id == node),
                "the collapsed parent hides its child's row"
            );
            node
        })
        .unwrap();
    run_until_idle(&mut app);

    let trigger = menus::point(&app, entity, "command-palette-trigger", None);
    click_at(&mut app, trigger);
    let source = input_source(&app, entity);
    type_field(&mut app, entity, &source, "BeaconAnchor");
    assert_eq!(
        selected_key(&app, entity),
        Some(format!(
            "{:?}",
            acacia_ui_mount::UISelectionKey::Text(format!("node:{node}"))
        ))
    );
    submit_field(&mut app, entity, source);
    assert!(!is_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.selected_node_id, node);

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn command_palette_panel_row_icon_keeps_width_gap_and_full_label() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);

    let trigger = menus::point(&app, entity, "command-palette-trigger", None);
    click_at(&mut app, trigger);
    let source = input_source(&app, entity);
    type_field(&mut app, entity, &source, "Game View");

    let key = acacia_ui_mount::UISelectionKey::Text("panel:game-view".into());
    let rows = activity::rows(&app, entity, "command-palette-results");
    let panel_row = rows
        .iter()
        .find(|row| row.key == key)
        .expect("Game View panel row is published");
    assert_eq!(
        panel_row
            .field(acacia_ui_api::UICollectionFieldId::from_name("palette-icon"))
            .and_then(acacia_ui_mount::UIBindingValue::as_text),
        Some("palette-icon-panel")
    );

    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let list = document.element_handle(&app.world, "command-palette-results").unwrap();
        let row = document
            .collection_item_handle(&app.world, list, &key, "command-palette-row")
            .unwrap();
        let icon = document
            .collection_item_handle(&app.world, list, &key, "command-palette-icon")
            .unwrap();
        let label = document
            .collection_item_handle(&app.world, list, &key, "command-palette-label")
            .unwrap();
        let category = document
            .collection_item_handle(&app.world, list, &key, "command-palette-category")
            .unwrap();

        let row_rect = acacia_ui_mount::presentation_element_rect(&app.world, document, row).unwrap();
        let icon_rect = acacia_ui_mount::presentation_element_rect(&app.world, document, icon).unwrap();
        let label_rect = acacia_ui_mount::presentation_element_rect(&app.world, document, label).unwrap();
        let category_rect = acacia_ui_mount::presentation_element_rect(&app.world, document, category).unwrap();

        assert_eq!(icon_rect.width.get(), 14.0);
        assert_eq!(icon_rect.height.get(), 14.0);
        assert_eq!(icon_rect.x, row_rect.x + 12.0);
        assert_eq!(label_rect.x - (icon_rect.x + icon_rect.width.get()), 8.0);
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, label).unwrap(),
            "Game View"
        );
        assert!(
            label_rect.width.get() >= 400.0,
            "panel label must occupy the remaining row width, got {}",
            label_rect.width.get()
        );
        assert_eq!(category_rect.x - (label_rect.x + label_rect.width.get()), 8.0);
    }

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn command_palette_lists_non_menu_commands_and_shows_window_titles() {
    use acacia_editor_host::managed_editor::{
        AssetActionDeclaration, CommandDeclaration, EditorWindowDeclaration, ExtensionProvider,
        LoadedEditorDeclarations, ManagedEditorDeclarations, ShortcutDeclaration,
        presentation::EditorDeclarationSnapshot,
    };
    use acacia_editor_ui::authoring::EditorAuthoring;

    let (mut app, thread, entity) = service_fixture();
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        commands: vec![
                            CommandDeclaration {
                                id: "studio.ping".into(),
                                display_name: "Ping World".into(),
                                category: "Shortcuts".into(),
                                description: String::new(),
                            },
                            CommandDeclaration {
                                id: "menu:Assets/Inspect Model".into(),
                                display_name: "Inspect Model".into(),
                                category: "Assets".into(),
                                description: String::new(),
                            },
                        ],
                        shortcuts: vec![ShortcutDeclaration {
                            command_id: "studio.ping".into(),
                            shortcut: "F9".into(),
                            context: None,
                        }],
                        asset_actions: vec![AssetActionDeclaration {
                            id: "menu:Assets/Inspect Model".into(),
                            menu_path: "Assets/Inspect Model".into(),
                            display_name: "Inspect Model".into(),
                            extensions: vec![".glb".into()],
                            icon_id: "document".into(),
                            order: 0,
                            command_id: Some("menu:Assets/Inspect Model".into()),
                        }],
                        windows: vec![EditorWindowDeclaration {
                            id: "studio.palette_tool".into(),
                            title: "Palette Tool".into(),
                            category: "Tools".into(),
                            default_dock_area: "Right".into(),
                            instances: Default::default(),
                            opens: Vec::new(),
                        }],
                        ..Default::default()
                    },
                    ExtensionProvider::CoreClr,
                ))
                .unwrap();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(&mut app);
    if let Some(frame) = app.world.resource_mut::<EditorDock>().frames.get_mut(&0) {
        frame.menu.retain(|entry| entry.id != "studio.palette_tool");
    }

    let trigger = menus::point(&app, entity, "command-palette-trigger", None);
    click_at(&mut app, trigger);
    let source = input_source(&app, entity);

    type_field(&mut app, entity, &source, "Ping World");
    let ping_key = acacia_ui_mount::UISelectionKey::Text("cmd:managed:studio.ping".into());
    let rows = activity::rows(&app, entity, "command-palette-results");
    let ping_row = rows
        .iter()
        .find(|row| row.key == ping_key)
        .expect("non-menu declared command must appear in command palette");
    assert_eq!(
        ping_row
            .field(acacia_ui_api::UICollectionFieldId::from_name("palette-label"))
            .and_then(acacia_ui_mount::UIBindingValue::as_text),
        Some("Ping World")
    );
    assert_eq!(
        ping_row
            .field(acacia_ui_api::UICollectionFieldId::from_name("palette-shortcut"))
            .and_then(acacia_ui_mount::UIBindingValue::as_text),
        Some("F9")
    );

    type_field(&mut app, entity, &source, "Inspect Model");
    let inspect_key = acacia_ui_mount::UISelectionKey::Text("cmd:managed:menu:Assets/Inspect Model".into());
    let rows = activity::rows(&app, entity, "command-palette-results");
    assert!(
        !rows.iter().any(|row| row.key == inspect_key),
        "extension-filtered Assets command disabled for current selection must stay hidden in palette"
    );

    type_field(&mut app, entity, &source, "Palette Tool");
    let panel_key = acacia_ui_mount::UISelectionKey::Text("panel:studio.palette_tool".into());
    let rows = activity::rows(&app, entity, "command-palette-results");
    let panel_row = rows
        .iter()
        .find(|row| row.key == panel_key)
        .expect("declared window must be findable by its title in command palette");
    assert_eq!(
        panel_row
            .field(acacia_ui_api::UICollectionFieldId::from_name("palette-label"))
            .and_then(acacia_ui_mount::UIBindingValue::as_text),
        Some("Palette Tool")
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
