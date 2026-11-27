//! The project list and the panes around it.

use acacia_launcher::presentation::list::ProjectSort;

use super::*;
use crate::parity::create;

/// The list takes every column the inspector leaves it, and the inspector
/// keeps its width however wide the window is.
#[test]
fn the_list_takes_the_free_width_beside_a_fixed_inspector() {
    let fixture = Fixture::new();
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let rect =
        |id| acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, fixture.element(id)).unwrap();
    let (list, details) = (rect("project-list"), rect("details"));
    assert_eq!(details.width.get(), 330.0);
    assert_eq!(list.width.get(), 1120.0 - 330.0);
    assert_eq!(list.x + list.width.get(), details.x);
    assert_eq!(list.height.get(), details.height.get());
}

/// Whether the project list has a row keyed `key`.
fn listed(fixture: &Fixture, key: &str) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    document
        .collection_item_handle(
            fixture.element("projects"),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            "project-card",
        )
        .is_some()
}

fn classes(fixture: &Fixture, element: acacia_ui_api::UiElementId) -> Vec<String> {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let node = document.resolve(element).unwrap();
    document.view().classes(node).to_vec()
}

fn visible(fixture: &Fixture, element: acacia_ui_api::UiElementId) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    document.is_visible_at(document.resolve(element).unwrap())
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
    assert!(dot(second).iter().any(|class| class == "running"));
    assert!(dot(first).iter().any(|class| class == "idle"));
    let store = fixture.app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(
            store.get(fixture.canvas).unwrap(),
            fixture.item("projects", second, "card-status")
        )
        .unwrap(),
        "Open in editor"
    );
}

/// The text one row's `id` shows.
fn row_text(fixture: &Fixture, key: &str, id: &str) -> String {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_text(store.get(fixture.canvas).unwrap(), fixture.item("projects", key, id)).unwrap()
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
        let store = fixture.app.world.resource::<UiDocumentStore>();
        let mounted = store.get(fixture.canvas).unwrap();
        let header = fixture.item("projects", "header:Recent", "section-header");
        let node = mounted.resolve(header).unwrap();
        assert_eq!(text(mounted.view(), node), "Recent · 1");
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
    assert!(class("card-body").iter().any(|class| class == "missing"));
    assert!(class("status-dot").iter().any(|class| class == "missing"));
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
        Some(acacia_ui_mount::UiSelectionKey::Text("last-opened".into()))
    );
    fixture.click(fixture.element("project-sort"));
    fixture.click(fixture.element("sort-name"));
    assert_eq!(fixture.state().controller.list().sort, ProjectSort::Name);
    assert_eq!(
        fixture.selected_key("project-sort"),
        Some(acacia_ui_mount::UiSelectionKey::Text("name".into()))
    );
}
