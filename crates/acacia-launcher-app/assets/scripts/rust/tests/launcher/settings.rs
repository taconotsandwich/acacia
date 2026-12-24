//! The top bar's tabs and engine build, and the Settings tab: the projects
//! and packages folders, the graphics select and the About section.

use std::fs;

use acacia_core::GraphicsBackendPreference;
use acacia_launcher_ui::state::{FolderTarget, Tab};
use acacia_window::WindowCommand;

use super::*;

/// Whether `id` is shown.
fn visible(fixture: &Fixture, id: &str) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    !document.is_hidden_at(
        &fixture.app.world,
        document.resolve(&fixture.app.world, fixture.element(id)).unwrap(),
    )
}

/// Whether the label `id` is shown, and the text it shows.
fn shown(fixture: &Fixture, id: &str) -> (bool, String) {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let text = acacia_ui_mount::presentation_text(
        &fixture.app.world,
        store.get(fixture.canvas).unwrap(),
        fixture.element(id),
    );
    (visible(fixture, id), text.unwrap())
}

fn has_class(fixture: &Fixture, id: &str, class: &str) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let node = document.resolve(&fixture.app.world, fixture.element(id)).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
    views.tree(document).classes(node).iter().any(|name| name == class)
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
    for browse in ["browse-root", "browse-package-root"] {
        assert_eq!(
            fixture.hint(fixture.element(browse)).as_deref(),
            Some("Browse for folder"),
            "{browse}"
        );
    }

    fixture.click(fixture.element("tab-projects"));
    assert_eq!(fixture.state().tab, Tab::Projects);
    assert!(visible(&fixture, "projects-page"));
    assert!(!visible(&fixture, "settings"));
}

/// The packages folder row shows the folder new packages go in, missing
/// until the first package makes it, and takes a typed or a browsed folder
/// as the projects folder row does. It changes the packages folder alone.
#[test]
fn the_packages_folder_is_shown_and_changed_like_the_projects_folder() {
    let mut fixture = Fixture::new();
    let packages = fixture.directory.path().join("packages");
    let projects = fixture.state().controller.project_root().to_owned();
    fixture.click(fixture.element("tab-settings"));
    let apply = fixture.element("apply-package-root");
    let caption = |fixture: &Fixture| shown(fixture, "package-root-caption").1;
    assert_eq!(
        shown(&fixture, "package-root-input"),
        (true, packages.display().to_string())
    );
    assert_eq!(
        caption(&fixture),
        "New packages are created here; the first one makes the folder"
    );
    assert!(!has_class(&fixture, "package-root-caption", "warn"));
    assert!(fixture.disabled(apply), "in use");

    fixture.text("package-root-input", "");
    assert!(fixture.disabled(apply), "empty");
    assert!(has_class(&fixture, "package-root-box", "is-invalid"));
    assert!(has_class(&fixture, "package-root-caption", "warn"));
    assert_eq!(caption(&fixture), "Enter the folder new packages go in");

    let kits = fixture.directory.path().join("kits");
    fs::create_dir(&kits).unwrap();
    fixture.text("package-root-input", kits.to_str().unwrap());
    assert!(!fixture.disabled(apply), "a new folder");
    assert!(!has_class(&fixture, "package-root-box", "is-invalid"));
    assert_eq!(caption(&fixture), "Apply to create new packages here");
    fixture.click(apply);
    assert_eq!(fixture.state().status, "Package root updated");
    assert_eq!(fixture.state().controller.package_root(), kits);
    assert_eq!(fixture.state().controller.project_root(), projects);
    assert!(fixture.disabled(apply), "applied");
    assert_eq!(caption(&fixture), "New packages are created here");
    let user_data = fixture.directory.path().join("user-data");
    let saved = || LauncherStore::at(user_data.clone()).load_config().unwrap().config;
    assert_eq!(saved().package_root, kits);

    fixture.click(fixture.element("browse-package-root"));
    assert_eq!(fixture.state().folder_request, Some(FolderTarget::PackageRoot));
    let answer = |fixture: &mut Fixture, path: Option<std::path::PathBuf>| {
        let state = &mut *fixture.app.world.resource_mut::<LauncherState>();
        state.folder_request = None;
        state.folder_result(FolderTarget::PackageRoot, path);
        fixture.settle();
    };
    answer(&mut fixture, None);
    assert_eq!(fixture.state().status, "Package root browse canceled");
    assert_eq!(fixture.state().controller.package_root(), kits);
    fixture.click(fixture.element("browse-package-root"));
    answer(&mut fixture, Some(packages.clone()));
    assert_eq!(fixture.state().status, "Package root updated");
    assert!(packages.is_dir(), "a packages folder applied is made");
    assert_eq!(shown(&fixture, "package-root-input").1, packages.display().to_string());
    assert_eq!(caption(&fixture), "New packages are created here");
    assert_eq!((saved().package_root, saved().project_root), (packages, projects));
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
        let store = fixture.app.world.resource::<UIDocumentStore>();
        let launcher = store.get(fixture.canvas).unwrap();
        for (id, label) in [("graphics-native", native()), ("graphics-wgpu", "wgpu")] {
            assert_eq!(
                acacia_ui_mount::presentation_text(&fixture.app.world, launcher, fixture.element(id)).unwrap(),
                label
            );
        }
    }
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui_mount::UISelectionKey::Text("native".into()))
    );

    fixture.click(fixture.element("graphics-backend"));
    fixture.click(fixture.element("graphics-wgpu"));

    assert_eq!(
        fixture.state().controller.graphics_backend(),
        GraphicsBackendPreference::Wgpu
    );
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui_mount::UISelectionKey::Text("wgpu".into()))
    );
    assert_eq!(shown(&fixture, "build-backend").1, "wgpu");
    let saved = LauncherStore::at(fixture.directory.path().join("user-data"))
        .load_config()
        .unwrap()
        .config;
    assert_eq!(saved.graphics_backend, GraphicsBackendPreference::Wgpu);

    // The select shows the controller's choice, not only the last click.
    {
        let mut state = fixture.app.world.resource_mut::<LauncherState>();
        state
            .controller
            .change_graphics_backend(GraphicsBackendPreference::Native)
            .unwrap();
        state.revision += 1;
    }
    fixture.settle();
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui_mount::UISelectionKey::Text("native".into()))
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
    fixture.click(fixture.element("project-filter"));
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
    let mut fixture = Fixture::new();
    fixture.app.world.resource_mut::<WindowMenus>().set_native(true);
    fixture.settle();

    let search = fixture.element("project-filter");
    fixture.click(search);
    fixture.commit_text("alpha");
    assert_eq!(shown(&fixture, "project-filter").1, "alpha");

    fixture.app.world.resource_mut::<WindowCommands>().queue.clear();
    {
        let mut menus = fixture.app.world.resource_mut::<WindowMenus>();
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
    assert_eq!(shown(&fixture, "project-filter").1, "");

    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "undo", true)
    );
    fixture.settle();
    assert_eq!(shown(&fixture, "project-filter").1, "alpha");

    assert!(
        fixture
            .app
            .world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "redo", true)
    );
    fixture.settle();
    assert_eq!(shown(&fixture, "project-filter").1, "");
}

/// One entry of a native menu as a line: a system action by name, `-` for a
/// separator, and an item as its id, label and shortcut.
fn menu_line(entry: &acacia_window::WindowMenuEntry) -> String {
    use acacia_window::WindowMenuEntry;

    match entry {
        WindowMenuEntry::System(action) => format!("{action:?}"),
        WindowMenuEntry::Separator => "-".to_owned(),
        WindowMenuEntry::Item(item) => {
            let keys = item.shortcut.as_ref().map_or_else(String::new, |shortcut| {
                let primary = if shortcut.primary { "Primary+" } else { "" };
                let shift = if shortcut.shift { "Shift+" } else { "" };
                let alt = if shortcut.alt { "Alt+" } else { "" };
                format!(" {primary}{shift}{alt}{}", shortcut.key)
            });
            format!("{} {}{keys}", item.id, item.label)
        }
        WindowMenuEntry::Menu(menu) => format!("menu {}", menu.id),
    }
}

#[test]
fn native_app_menu_holds_its_items_in_order() {
    let mut fixture = Fixture::new();
    fixture.app.world.resource_mut::<WindowMenus>().set_native(true);
    fixture.settle();

    let menus = fixture.app.world.resource::<WindowMenus>();
    let entries = menus.get(PRIMARY_WINDOW_ID);
    let titles: Vec<&str> = entries.iter().map(|menu| menu.label.as_str()).collect();
    assert_eq!(titles, ["Acacia", "Edit", "Window"]);
    let lines = |index: usize| entries[index].entries.iter().map(menu_line).collect::<Vec<_>>();
    assert_eq!(
        lines(0),
        [
            "About",
            "-",
            "settings Settings… Primary+Keyboard/Comma",
            "-",
            "Hide",
            "HideOthers",
            "ShowAll",
            "-",
            "quit Quit Acacia Primary+Keyboard/KeyQ",
        ]
    );
    assert_eq!(
        lines(1),
        [
            "undo Undo Primary+Keyboard/KeyZ",
            "redo Redo Primary+Shift+Keyboard/KeyZ",
            "-",
            "cut Cut Primary+Keyboard/KeyX",
            "copy Copy Primary+Keyboard/KeyC",
            "paste Paste Primary+Keyboard/KeyV",
            "select-all Select All Primary+Keyboard/KeyA",
        ]
    );
    assert_eq!(lines(2), ["Minimize", "Zoom"]);
}

#[test]
fn settings_subpanel_details_collapse_and_expand_on_summary_click() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("tab-settings"));
    let version = fixture.element("about-version");
    assert!(fixture.shows(version));
    let summary = {
        let store = fixture.app.world.resource::<UIDocumentStore>();
        let document = store.get(fixture.canvas).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
        let view = views.tree(document);
        let about = document.resolve(&fixture.app.world, version).unwrap();
        let mut cursor = Some(about);
        let details = std::iter::from_fn(|| {
            let current = cursor?;
            cursor = view.parent(current);
            Some(current)
        })
        .find(|&node| view.tag(node) == "details")
        .expect("About subpanel is a <details>");
        view.children(details)
            .iter()
            .copied()
            .find(|&node| view.tag(node) == "summary")
            .expect("About subpanel has a <summary>")
    };
    fixture.click(summary);
    assert!(!fixture.shows(version), "clicking summary collapses the body");
    fixture.click(summary);
    assert!(fixture.shows(version), "clicking summary again expands the body");
}
