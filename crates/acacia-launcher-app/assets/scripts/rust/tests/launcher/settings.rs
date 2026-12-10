//! The top bar's tabs and engine build, and the Settings tab: the projects
//! folder, the graphics select and the About section.

use acacia_core::GraphicsBackendPreference;
use acacia_launcher_ui::state::Tab;
use acacia_window::WindowCommand;

use super::*;

/// Whether `id` is shown.
fn visible(fixture: &Fixture, id: &str) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    document.is_visible_at(document.resolve(fixture.element(id)).unwrap())
}

/// Whether the label `id` is shown, and the text it shows.
fn shown(fixture: &Fixture, id: &str) -> (bool, String) {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let text = acacia_ui_mount::presentation_text(store.get(fixture.canvas).unwrap(), fixture.element(id));
    (visible(fixture, id), text.unwrap())
}

fn has_class(fixture: &Fixture, id: &str, class: &str) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let node = document.resolve(fixture.element(id)).unwrap();
    document.view().classes(node).iter().any(|name| name == class)
}

fn native() -> &'static str {
    if cfg!(target_os = "macos") { "Metal" } else { "Vulkan" }
}

#[test]
fn the_tabs_switch_between_the_projects_and_settings() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.state().tab, Tab::Projects);
    assert!(visible(&fixture, "projects-page"));
    assert!(!visible(&fixture, "settings"));
    assert!(has_class(&fixture, "tab-projects", "is-active"));
    assert!(!has_class(&fixture, "tab-settings", "is-active"));

    fixture.click(fixture.element("tab-settings"));
    assert_eq!(fixture.state().tab, Tab::Settings);
    assert!(!visible(&fixture, "projects-page"));
    assert!(visible(&fixture, "settings"));
    assert!(!has_class(&fixture, "tab-projects", "is-active"));
    assert!(has_class(&fixture, "tab-settings", "is-active"));
    assert_eq!(
        fixture.hint(fixture.element("browse-root")).as_deref(),
        Some("Browse for folder")
    );

    fixture.click(fixture.element("tab-projects"));
    assert_eq!(fixture.state().tab, Tab::Projects);
    assert!(visible(&fixture, "projects-page"));
    assert!(!visible(&fixture, "settings"));
}

#[test]
fn the_top_bar_and_about_show_the_engine_build() {
    let fixture = Fixture::new();
    assert_eq!(shown(&fixture, "build-backend"), (true, native().into()));
    assert_eq!(shown(&fixture, "build-version"), (true, "0.4.0".into()));
    assert_eq!(shown(&fixture, "build-commit"), (true, COMMIT[..12].into()));
    assert!(!visible(&fixture, "build-dirty"));
    assert_eq!(shown(&fixture, "about-version").1, "0.4.0");
    assert_eq!(shown(&fixture, "about-commit").1, COMMIT);
    assert_eq!(shown(&fixture, "about-tree").1, "Built from a clean tree");
    drop(fixture);

    let fixture = Fixture::with(engine(true), &[]);
    assert_eq!(shown(&fixture, "build-dirty"), (true, "dirty".into()));
    assert_eq!(
        shown(&fixture, "about-tree").1,
        "Built from a tree with uncommitted changes"
    );
}

#[test]
fn copy_puts_the_full_engine_build_on_the_clipboard() {
    let mut fixture = Fixture::with(engine(true), &[]);
    fixture.click(fixture.element("tab-settings"));
    fixture.click(fixture.element("copy-build"));
    let copied: Vec<_> = fixture
        .app
        .world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            WindowCommand::WriteClipboardText { id, text, .. } => Some((*id, text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(copied, [(PRIMARY_WINDOW_ID, format!("Acacia 0.4.0 ({COMMIT}, dirty)"))]);
    assert_eq!(fixture.state().status, "Copied build info");
}

#[test]
fn the_graphics_select_starts_native_and_keeps_the_chosen_backend() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("tab-settings"));
    {
        let store = fixture.app.world.resource::<UiDocumentStore>();
        let launcher = store.get(fixture.canvas).unwrap();
        for (id, label) in [("graphics-native", native()), ("graphics-wgpu", "wgpu")] {
            assert_eq!(
                acacia_ui_mount::presentation_text(launcher, fixture.element(id)).unwrap(),
                label
            );
        }
    }
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui_mount::UiSelectionKey::Text("native".into()))
    );

    fixture.click(fixture.element("graphics-backend"));
    fixture.click(fixture.element("graphics-wgpu"));

    assert_eq!(
        fixture.state().controller.graphics_backend(),
        GraphicsBackendPreference::Wgpu
    );
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui_mount::UiSelectionKey::Text("wgpu".into()))
    );
    assert_eq!(shown(&fixture, "build-backend").1, "wgpu");
    let saved = LauncherStore::at(fixture.directory.path().join("user-data"))
        .load_config()
        .unwrap()
        .config;
    assert_eq!(saved.graphics_backend, GraphicsBackendPreference::Wgpu);

    // The select shows the controller's choice, not only the last click.
    {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state
            .controller
            .change_graphics_backend(GraphicsBackendPreference::Native)
            .unwrap();
        state.revision += 1;
    }
    fixture.settle();
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui_mount::UiSelectionKey::Text("native".into()))
    );
}

#[test]
fn native_app_menu_publishes_entries_tracks_text_focus_and_runs_settings_and_quit() {
    use acacia_window::{WindowMenuEntry, WindowSystemMenuItem};

    let mut fixture = Fixture::new();
    fixture.app.world.resource_mut::<WindowMenus>().set_native(true);
    fixture.settle();

    {
        let menus = fixture.app.world.resource::<WindowMenus>();
        let entries = menus.get(PRIMARY_WINDOW_ID);
        let ids: Vec<&str> = entries.iter().map(|menu| menu.id.as_str()).collect();
        assert_eq!(ids, ["menu-application", "menu-edit", "menu-window"]);
        assert!(matches!(
            entries[0].entries.first(),
            Some(WindowMenuEntry::System(WindowSystemMenuItem::About))
        ));
        assert!(matches!(
            entries[2].entries.as_slice(),
            [
                WindowMenuEntry::System(WindowSystemMenuItem::Minimize),
                WindowMenuEntry::System(WindowSystemMenuItem::Zoom),
            ]
        ));
        for entry in &entries[1].entries {
            if let WindowMenuEntry::Item(item) = entry {
                assert!(!item.enabled, "{} should be disabled without text focus", item.id);
            }
        }
    }

    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "settings", false)
    );
    fixture.settle();
    assert_eq!(fixture.state().tab, Tab::Settings);

    fixture.click(fixture.element("tab-projects"));
    fixture.click(fixture.element("project-search"));
    {
        let menus = fixture.app.world.resource::<WindowMenus>();
        let edit = &menus.get(PRIMARY_WINDOW_ID)[1];
        for entry in &edit.entries {
            if let WindowMenuEntry::Item(item) = entry {
                assert!(
                    item.enabled,
                    "{} should be enabled while a text field has focus",
                    item.id
                );
            }
        }
    }

    fixture.app.world.resource_mut::<WindowCommands>().queue.clear();
    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "quit", true)
    );
    fixture.settle();
    assert!(
        fixture
            .app
            .world
            .resource::<WindowCommands>()
            .queue
            .contains(&WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID })
    );
}

#[test]
fn native_edit_menu_routes_commands_to_focused_launcher_field() {
    use acacia_window::WindowTextEvent;

    let mut fixture = Fixture::new();
    fixture.app.world.resource_mut::<WindowMenus>().set_native(true);
    fixture.settle();

    let search = fixture.element("project-search");
    fixture.click(search);
    {
        let frames = fixture.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::Text(WindowTextEvent::Committed("alpha".into())),
        });
    }
    fixture.settle();
    assert_eq!(shown(&fixture, "project-search").1, "alpha");

    fixture.app.world.resource_mut::<WindowCommands>().queue.clear();
    {
        let menus = fixture.app.world.resource_mut::<WindowMenus>();
        assert!(menus.activate(PRIMARY_WINDOW_ID, "select-all", true));
        assert!(menus.activate(PRIMARY_WINDOW_ID, "copy", true));
    }
    fixture.settle();
    assert!(
        fixture
            .app
            .world
            .resource::<WindowCommands>()
            .queue
            .iter()
            .any(|command| matches!(command, WindowCommand::WriteClipboardText { text, .. } if text == "alpha"))
    );

    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "cut", true)
    );
    fixture.settle();
    assert_eq!(shown(&fixture, "project-search").1, "");

    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "undo", true)
    );
    fixture.settle();
    assert_eq!(shown(&fixture, "project-search").1, "alpha");

    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "redo", true)
    );
    fixture.settle();
    assert_eq!(shown(&fixture, "project-search").1, "");
}
