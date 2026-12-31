use super::*;
use acacia_editor_host::managed_editor::{
    CommandDeclaration, EditorWindowDeclaration, ExtensionProvider, LoadedEditorDeclarations,
    ManagedEditorDeclarations, ShortcutDeclaration, presentation::EditorDeclarationSnapshot,
};
use acacia_editor_ui::{authoring::EditorAuthoring, dock::EditorDock};

pub(super) const WINDOW: &str = "fixture.window";

/// A command whose F9 works only in the fixture window. Its Rust provider
/// has no handler, so running it posts a toast saying so.
pub(super) fn install(app: &mut App, thread: &SessionThread, shortcut: &'static str) {
    let declarations = thread
        .handle()
        .with_services(move |services| {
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
                        commands: vec![CommandDeclaration {
                            id: "fixture.next".into(),
                            display_name: "Next".into(),
                            category: "Shortcuts".into(),
                            description: String::new(),
                        }],
                        shortcuts: vec![ShortcutDeclaration {
                            command_id: "fixture.next".into(),
                            shortcut: shortcut.into(),
                            context: Some(WINDOW.into()),
                        }],
                        ..Default::default()
                    },
                    ExtensionProvider::Linked,
                ))
                .unwrap();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(app);
}

/// The middle of the pane showing `panel` in the main window.
pub(super) fn pane(app: &App, panel: &str) -> [f32; 2] {
    let dock = app.world.resource::<EditorDock>();
    let origin = dock.bounds[&0];
    let leaf = dock.frames[&0]
        .leaves
        .iter()
        .find(|leaf| leaf.selected_panel == panel)
        .unwrap();
    [origin[0] + leaf.x + leaf.w / 2.0, origin[1] + leaf.y + leaf.h / 2.0]
}

fn f9(app: &mut App) {
    viewport::keys(app, &[("F9", true), ("F9", false)]);
}

#[test]
fn declared_shortcut_runs_its_command_only_in_its_window() {
    let (mut app, thread, entity) = service_fixture();
    install(&mut app, &thread, "F9");
    // The Inspector's pane shows the fixture window in its place.
    for leaf in &mut app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
    {
        if leaf.selected_panel == "inspector" {
            leaf.selected_panel = WINDOW.into();
        }
    }
    run_until_idle(&mut app);

    f9(&mut app);
    assert!(
        notifications::toasts(&app, entity).is_empty(),
        "no window has focus yet"
    );

    let hierarchy = pane(&app, "world-hierarchy");
    click_at(&mut app, hierarchy);
    f9(&mut app);
    assert!(
        notifications::toasts(&app, entity).is_empty(),
        "the Hierarchy has focus"
    );

    let window = pane(&app, WINDOW);
    click_at(&mut app, window);
    f9(&mut app);
    let toasts = notifications::toasts(&app, entity);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].0.contains("no executable Rust command handler"), "{toasts:?}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Declared items on the bracket and digit keys: the menu bar writes each
/// chord with the character its key types, and the chord runs the item.
#[test]
fn bracket_and_digit_chords_read_as_their_characters_and_run_their_items() {
    use acacia_editor_host::managed_editor::MenuItemDeclaration;

    let (mut app, thread, entity) = service_fixture();
    let items = [
        ("fixture.left", "Fixture/Left", "Ctrl+["),
        ("fixture.right", "Fixture/Right", "Ctrl+]"),
        ("fixture.one", "Fixture/One", "Alt+1"),
        ("fixture.equals", "Fixture/Equals", "Ctrl+="),
        ("fixture.backquote", "Fixture/Backquote", "Shift+`"),
    ];
    let declarations = thread
        .handle()
        .with_services(move |services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        commands: items
                            .iter()
                            .map(|(id, _, _)| CommandDeclaration {
                                id: (*id).into(),
                                display_name: (*id).into(),
                                category: "Test".into(),
                                description: String::new(),
                            })
                            .collect(),
                        menu_items: items
                            .iter()
                            .map(|(id, path, _)| MenuItemDeclaration {
                                path: (*path).into(),
                                command_id: (*id).into(),
                                order: 0,
                            })
                            .collect(),
                        shortcuts: items
                            .iter()
                            .map(|(id, _, chord)| ShortcutDeclaration {
                                command_id: (*id).into(),
                                shortcut: (*chord).into(),
                                context: None,
                            })
                            .collect(),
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
    let labels: Vec<_> = items
        .iter()
        .map(|(id, _, _)| {
            menu_items::row_text(
                &app,
                entity,
                "menu-declared-bar-0",
                &format!("managed:{id}"),
                "shortcut",
            )
        })
        .collect();
    let primary = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    assert_eq!(
        labels,
        [
            format!("{primary}+["),
            format!("{primary}+]"),
            "Alt+1".into(),
            format!("{primary}+="),
            "Shift+`".into(),
        ]
    );

    viewport::keys(
        &mut app,
        &[
            ("ControlLeft", true),
            ("BracketLeft", true),
            ("BracketLeft", false),
            ("ControlLeft", false),
        ],
    );
    let toasts = notifications::toasts(&app, entity);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].0.contains("'fixture.left'"), "{toasts:?}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn declared_shortcuts_replace_builtin_chords_and_report_once() {
    use acacia_editor_host::managed_editor::MenuItemDeclaration;
    use acacia_window::{PRIMARY_WINDOW_ID, WindowMenus};

    let (mut app, thread, entity) = service_fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        commands: ["fixture.duplicate", "fixture.undo"]
                            .into_iter()
                            .map(|id| CommandDeclaration {
                                id: id.into(),
                                display_name: id.into(),
                                category: "Tests".into(),
                                description: String::new(),
                            })
                            .collect(),
                        menu_items: vec![MenuItemDeclaration {
                            path: "Tests/Undo".into(),
                            command_id: "fixture.undo".into(),
                            order: 0,
                        }],
                        shortcuts: [("fixture.duplicate", "Ctrl+D"), ("fixture.undo", "Ctrl+Z")]
                            .into_iter()
                            .map(|(command, shortcut)| ShortcutDeclaration {
                                command_id: command.into(),
                                shortcut: shortcut.into(),
                                context: None,
                            })
                            .collect(),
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
    let before = shortcut_scope::node_count(&thread);
    let primary = if cfg!(target_os = "macos") {
        "MetaLeft"
    } else {
        "ControlLeft"
    };
    for key in ["KeyD", "KeyZ", "KeyD"] {
        viewport::keys(
            &mut app,
            &[(primary, true), (key, true), (key, false), (primary, false)],
        );
        assert_eq!(shortcut_scope::node_count(&thread), before, "{key}");
    }
    let toasts = notifications::toasts(&app, entity);
    for command in ["fixture.duplicate", "fixture.undo"] {
        assert!(toasts.iter().any(|toast| toast.0.contains(command)), "{toasts:?}");
        let reports: Vec<_> = thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .filter(|entry| entry.source == "shortcuts" && entry.message.contains(command))
            .map(|entry| entry.message.clone())
            .collect();
        assert_eq!(reports.len(), 1, "{reports:?}");
    }
    {
        let menus = app.world.resource::<WindowMenus>();
        for id in ["duplicate", "undo"] {
            let builtin = menus
                .get(PRIMARY_WINDOW_ID)
                .iter()
                .find_map(|menu| menu.item(id))
                .unwrap();
            assert!(builtin.shortcut.is_none(), "{builtin:?}");
        }
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_window_shortcut_replaces_the_builtin_chord_in_its_context() {
    let (mut app, thread, entity) = service_fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    install(&mut app, &thread, "F2");
    for leaf in &mut app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
    {
        if leaf.selected_panel == "inspector" {
            leaf.selected_panel = WINDOW.into();
        }
    }
    run_until_idle(&mut app);
    let window = pane(&app, WINDOW);
    click_at(&mut app, window);

    viewport::keys(&mut app, &[("F2", true), ("F2", false)]);

    assert_eq!(shortcut_scope::renaming(&thread), None);
    let toasts = notifications::toasts(&app, entity);
    assert!(
        toasts.iter().any(|toast| toast.0.contains("fixture.next")),
        "{toasts:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn extension_filtered_asset_shortcut_only_fires_for_matching_asset() {
    use acacia_editor::{
        session::EditorSession,
        state::{AssetEntry, EditorState},
    };
    use acacia_editor_host::managed_editor::AssetActionDeclaration;

    crate::initialize_editor_registry();
    let png_id = acacia_core::AssetId::new().to_string();
    let txt_id = acacia_core::AssetId::new().to_string();
    let mut state = EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(png_id.clone(), "icon", "image", "assets/icons/icon.png"),
        AssetEntry::new(txt_id.clone(), "readme", "text", "assets/notes/readme.txt"),
    ]);
    let mut session = EditorSession::from_state(state);
    assert!(session.select_asset(&png_id).is_success());
    let (mut app, thread, entity) = service_fixture_with(session);
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        commands: vec![CommandDeclaration {
                            id: "menu:Assets/Inspect Note".into(),
                            display_name: "Inspect Note".into(),
                            category: "Assets".into(),
                            description: String::new(),
                        }],
                        asset_actions: vec![AssetActionDeclaration {
                            id: "menu:Assets/Inspect Note".into(),
                            menu_path: "Assets/Inspect Note".into(),
                            display_name: "Inspect Note".into(),
                            extensions: vec![".txt".into()],
                            icon_id: "document".into(),
                            order: 0,
                            command_id: Some("menu:Assets/Inspect Note".into()),
                        }],
                        shortcuts: vec![ShortcutDeclaration {
                            command_id: "menu:Assets/Inspect Note".into(),
                            shortcut: "F9".into(),
                            context: None,
                        }],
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
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, png_id);

    f9(&mut app);
    assert!(
        notifications::toasts(&app, entity).is_empty(),
        "extension-filtered Assets shortcut must not fire when a non-matching .png is selected"
    );

    let txt_selected = txt_id.clone();
    thread
        .handle()
        .with_session(move |session| {
            assert!(session.select_asset(&txt_selected).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, txt_id);

    f9(&mut app);
    let toasts = notifications::toasts(&app, entity);
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert!(toasts[0].0.contains("no executable Rust command handler"), "{toasts:?}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
