//! The project list and the panes around it.

use std::{fs, path::PathBuf};

use acacia_launcher::presentation::list::ProjectSort;
use acacia_launcher_ui::state::FolderTarget;
use acacia_window::{WindowCommand, WindowMenus};

use super::*;
use crate::parity::create;

/// The list takes every column the inspector leaves it, and the inspector
/// keeps its width however wide the window is.
#[test]
fn the_list_takes_the_free_width_beside_a_fixed_inspector() {
    let fixture = Fixture::new();
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let rect =
        |id| acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, fixture.element(id)).unwrap();
    let (list, details) = (rect("project-list"), rect("details"));
    assert_eq!(details.width.get(), 330.0);
    assert_eq!(list.x, 4.0);
    assert_eq!(list.width.get(), 1120.0 - 330.0 - 12.0);
    assert_eq!(list.x + list.width.get() + 4.0, details.x);
    assert_eq!(list.height.get(), details.height.get());
}

/// Whether the project list has a row keyed `key`.
fn listed(fixture: &Fixture, key: &str) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    document
        .collection_item_handle(
            &fixture.app.world,
            fixture.element("projects"),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            "project-card",
        )
        .is_some()
}

fn classes(fixture: &Fixture, element: acacia_ui_api::UIElementId) -> Vec<String> {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let node = document.resolve(&fixture.app.world, element).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
    views.tree(document).classes(node).to_vec()
}

fn visible(fixture: &Fixture, element: acacia_ui_api::UIElementId) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    !document.is_hidden_at(
        &fixture.app.world,
        document.resolve(&fixture.app.world, element).unwrap(),
    )
}

#[test]
fn running_projects_list_above_the_recent_ones_with_their_own_dot() {
    let mut fixture = Fixture::with(engine(false), &["second"]);
    let first = create(&mut fixture, "first");
    let second = create(&mut fixture, "second");
    let (first, second) = (first.to_str().unwrap(), second.to_str().unwrap());
    let top = |key: &str, id: &str| fixture.center(fixture.item("projects", key, id))[1];
    let order = [
        top("header:Running", "section-header"),
        top(second, "project-card"),
        top("header:Recent", "section-header"),
        top(first, "project-card"),
    ];
    assert!(order.is_sorted(), "{order:?}");
    for header in ["header:Running", "header:Recent"] {
        assert!(!visible(&fixture, fixture.item("projects", header, "project-card")));
    }
    assert!(!visible(&fixture, fixture.item("projects", first, "section-header")));
    let dot = |key: &str| classes(&fixture, fixture.item("projects", key, "status-dot"));
    assert!(dot(second).iter().any(|class| class == "is-running"));
    assert_eq!(dot(first), ["status-dot"]);
    let store = fixture.app.world.resource::<UIDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &fixture.app.world,
            store.get(fixture.canvas).unwrap(),
            fixture.item("projects", second, "card-status")
        )
        .unwrap(),
        "Open in editor"
    );
}

/// The text one row's `id` shows.
fn row_text(fixture: &Fixture, key: &str, id: &str) -> String {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_text(
        &fixture.app.world,
        store.get(fixture.canvas).unwrap(),
        fixture.item("projects", key, id),
    )
    .unwrap()
}

/// A row names its project over where it is and says when it was last
/// opened; a project whose folder is gone says so, dimmed, with a hollow dot.
#[test]
fn rows_show_the_path_and_last_open_and_mark_a_missing_folder() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let key = first.to_str().unwrap();
    let subtitle = row_text(&fixture, key, "card-subtitle");
    assert!(std::path::Path::new(&subtitle).ends_with("first"), "{subtitle}");
    assert_eq!(row_text(&fixture, key, "card-status"), "Just now");
    {
        let store = fixture.app.world.resource::<UIDocumentStore>();
        let mounted = store.get(fixture.canvas).unwrap();
        let header = fixture.item("projects", "header:Recent", "section-header");
        let node = mounted.resolve(&fixture.app.world, header).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
        assert_eq!(text(views.tree(mounted), node), "Recent1");
    }

    std::fs::rename(&first, fixture.directory.path().join("gone")).unwrap();
    {
        let state = &mut *fixture.app.world.resource_mut::<LauncherState>();
        state.controller.refresh();
        state.revision += 1;
    }
    fixture.settle();
    assert_eq!(row_text(&fixture, key, "card-subtitle"), "Folder not found");
    let class = |id: &str| classes(&fixture, fixture.item("projects", key, id));
    assert!(class("card-body").iter().any(|class| class == "is-missing"));
    assert!(class("status-dot").iter().any(|class| class == "is-missing"));
}

/// A row whose project fails a check says which under its name, with a warning
/// dot, even when the editor still opens it.
#[test]
fn a_row_that_fails_a_check_names_it() {
    let mut fixture = Fixture::new();
    let path = fixture.directory.path().join("projects").join("older");
    fs::create_dir_all(&path).unwrap();
    fs::write(
        path.join("acacia.toml"),
        format!(
            "[project]\nname = \"older\"\nversion = \"0.1.0\"\n\n[engine]\nversion = \
             \"0.0.1-other\"\n\n[engine.packages]\nenabled = [\"{}\"]\n",
            acacia_engine_packages::host_platform_package_id()
        ),
    )
    .unwrap();
    {
        let state = &mut *fixture.app.world.resource_mut::<LauncherState>();
        state.controller.refresh();
        state.revision += 1;
    }
    fixture.settle();
    let key = path.to_str().unwrap();
    assert_eq!(
        row_text(&fixture, key, "card-subtitle"),
        format!(
            "Engine version differs: The project names engine 0.0.1-other; this engine is {}.",
            acacia_engine_identity::ENGINE_VERSION
        )
    );
    let class = |id: &str| classes(&fixture, fixture.item("projects", key, id));
    assert!(class("status-dot").iter().any(|class| class == "is-warn"));
    assert!(class("card-body").iter().any(|class| class == "is-warn"));
    assert!(!class("card-body").iter().any(|class| class == "is-invalid"));
}

/// The launcher opens on the project the list shows first.
#[test]
fn the_launcher_starts_on_the_first_project_listed() {
    let directory = tempfile::tempdir().unwrap();
    let controller = || {
        LauncherController::new(
            LauncherStore::at(directory.path().join("user-data")),
            LauncherConfig {
                project_root: directory.path().join("projects"),
                ..Default::default()
            },
            None,
        )
    };
    let mut first = controller();
    first.create("zed").unwrap();
    first.create("alpha").unwrap();
    let state = LauncherState::new(controller(), template_presets().unwrap(), engine(false));
    assert_eq!(state.controller.selection().unwrap().name, "alpha");
}

/// A filter that hides the selected project moves the selection to the first
/// project it still shows.
#[test]
fn the_selection_follows_the_filter() {
    let mut fixture = Fixture::new();
    let alpha = create(&mut fixture, "alpha");
    create(&mut fixture, "zed");
    fixture.text("project-filter", "alpha");
    assert_eq!(fixture.state().controller.selection().unwrap().path, alpha);
    fixture.text("project-filter", "nothing");
    assert!(fixture.state().controller.selection().is_none());
}

#[test]
fn the_filter_narrows_the_list_and_says_when_nothing_matches() {
    let mut fixture = Fixture::new();
    let alpha = create(&mut fixture, "alpha");
    let zed = create(&mut fixture, "zed");
    let (alpha, zed) = (alpha.to_str().unwrap(), zed.to_str().unwrap());
    assert!(listed(&fixture, alpha) && listed(&fixture, zed));

    fixture.text("project-filter", "ZED");
    assert_eq!(fixture.state().controller.list().filter, "ZED");
    assert!(!listed(&fixture, alpha) && listed(&fixture, zed));
    assert!(!visible(&fixture, fixture.element("no-matches")));

    fixture.text("project-filter", "nothing");
    assert!(!visible(&fixture, fixture.element("projects")));
    assert!(visible(&fixture, fixture.element("no-matches")));
    assert_eq!(
        fixture.label(fixture.element("no-matches-text")),
        "No projects match 'nothing'"
    );

    fixture.click(fixture.element("clear-filter"));
    assert_eq!(fixture.state().controller.list().filter, "");
    assert!(listed(&fixture, alpha) && listed(&fixture, zed));
    assert!(!visible(&fixture, fixture.element("no-matches")));
}

#[test]
fn the_sort_select_switches_between_last_opened_and_name() {
    let mut fixture = Fixture::new();
    create(&mut fixture, "first");
    assert_eq!(
        fixture.selected_key("project-sort"),
        Some(acacia_ui_mount::UISelectionKey::Text("last-opened".into()))
    );
    fixture.click(fixture.element("project-sort"));
    fixture.click(fixture.element("sort-name"));
    assert_eq!(fixture.state().controller.list().sort, ProjectSort::Name);
    assert_eq!(
        fixture.selected_key("project-sort"),
        Some(acacia_ui_mount::UISelectionKey::Text("name".into()))
    );
}

/// Import asks for a folder, and the project picked there joins the list
/// selected. A canceled picker leaves the list as it was.
#[test]
fn import_lists_and_selects_the_picked_project() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let outside = fixture.directory.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join("first");
    fs::rename(&first, &moved).unwrap();

    fixture.click(fixture.element("import-project"));
    assert!(matches!(fixture.state().folder_request, Some(FolderTarget::Import)));
    let answer = |fixture: &mut Fixture, path: Option<PathBuf>| {
        let state = &mut *fixture.app.world.resource_mut::<LauncherState>();
        state.folder_request = None;
        state.folder_result(FolderTarget::Import, path);
        fixture.settle();
    };
    answer(&mut fixture, None);
    assert_eq!(fixture.state().status, "Import canceled");
    assert!(!listed(&fixture, moved.to_str().unwrap()));

    fixture.click(fixture.element("import-project"));
    answer(&mut fixture, Some(moved.clone()));
    let status = fixture.state().status.clone();
    assert!(status.starts_with("Imported first"), "{status}");
    assert!(listed(&fixture, moved.to_str().unwrap()));
    assert_eq!(fixture.state().controller.selection().unwrap().path, moved);
}

#[test]
fn double_clicking_a_project_card_opens_the_project() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let second = create(&mut fixture, "second");
    // Second is currently selected; double-clicking first selects and opens it.
    let card = fixture.item("projects", first.to_str().unwrap(), "project-card");
    fixture.double_click(card);
    assert_eq!(fixture.state().controller.selection().unwrap().path, first);
    assert!(fixture.state().controller.opening(&first).is_some());
    assert!(fixture.state().controller.opening(&second).is_none());
}

#[test]
fn right_clicking_a_project_card_opens_the_context_menu_and_ignores_headers() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let _second = create(&mut fixture, "second");

    // Secondary-clicking a section header keeps the press and opens no menu.
    fixture.secondary(fixture.item("projects", "header:Recent", "section-header"));
    assert!(!fixture.popup_open("project-menu"));

    // Secondary-clicking a project card selects it and opens the context menu.
    fixture.secondary(fixture.item("projects", first.to_str().unwrap(), "project-card"));
    assert_eq!(fixture.state().controller.selection().unwrap().path, first);
    assert!(fixture.popup_open("project-menu"));
    assert!(!fixture.disabled(fixture.element("menu-open-editor")));
    assert!(!fixture.disabled(fixture.element("menu-reveal")));
    assert!(!fixture.disabled(fixture.element("copy-path")));
    assert!(!fixture.disabled(fixture.element("remove-project")));
    assert!(!fixture.disabled(fixture.element("trash-project")));

    // Copy Path puts the project path on the clipboard and closes the menu.
    fixture.app.world.resource_mut::<WindowCommands>().queue.clear();
    fixture.click(fixture.element("copy-path"));
    assert!(!fixture.popup_open("project-menu"));
    let copied = fixture
        .app
        .world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .find_map(|command| match command {
            WindowCommand::WriteClipboardText { text, .. } => Some(text.clone()),
            _ => None,
        });
    assert_eq!(copied.as_deref(), Some(first.to_str().unwrap()));
}

#[test]
fn native_context_menu_routes_copy_path_from_window_menus() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let _second = create(&mut fixture, "second");
    fixture.app.world.resource_mut::<WindowMenus>().set_native(true);
    fixture.settle();

    fixture.secondary(fixture.item("projects", first.to_str().unwrap(), "project-card"));
    assert!(!fixture.popup_open("project-menu"));
    let request = fixture
        .app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert_eq!(request.menu.id, "project-menu");
    assert_eq!(request.menu.item("open-editor").unwrap().label, "Open in Editor");
    assert_eq!(request.menu.item("reveal").unwrap().label, "Reveal in Finder");
    assert!(request.menu.item("copy-path").unwrap().enabled);
    assert_eq!(request.menu.item("remove-project").unwrap().label, "Remove from List…");
    assert!(request.menu.item("remove-project").unwrap().enabled);
    assert_eq!(request.menu.item("trash-project").unwrap().label, "Move to Trash…");

    fixture.app.world.resource_mut::<WindowCommands>().queue.clear();
    assert!(fixture.app.world.resource_mut::<WindowMenus>().finish_context(
        request.window,
        request.id,
        Ok(Some("copy-path".into())),
    ));
    fixture.settle();
    let copied = fixture
        .app
        .world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .find_map(|command| match command {
            WindowCommand::WriteClipboardText { text, .. } => Some(text.clone()),
            _ => None,
        });
    assert_eq!(copied.as_deref(), Some(first.to_str().unwrap()));
}

#[test]
fn locating_a_missing_project_replaces_its_entry_when_picked() {
    let mut fixture = Fixture::new();
    let old = create(&mut fixture, "lost");
    let outside = fixture.directory.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join("lost");
    fs::rename(&old, &moved).unwrap();
    fixture.refocus();

    let locate = fixture.element("locate-missing");
    assert!(fixture.shows(locate));
    fixture.click(locate);
    assert_eq!(
        fixture.state().folder_request,
        Some(FolderTarget::Relocate(old.clone()))
    );

    let state = &mut *fixture.app.world.resource_mut::<LauncherState>();
    state.folder_request = None;
    state.folder_result(FolderTarget::Relocate(old.clone()), Some(moved.clone()));
    fixture.settle();
    let status = fixture.state().status.clone();
    assert!(status.starts_with("Located lost"), "{status}");
    assert!(!listed(&fixture, old.to_str().unwrap()));
    assert!(listed(&fixture, moved.to_str().unwrap()));
    assert_eq!(fixture.state().controller.selection().unwrap().path, moved);
    assert!(!fixture.shows(fixture.element("locate-missing")));
    assert!(fixture.shows(fixture.element("open-editor")));
}
