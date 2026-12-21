//! Keyboard navigation: what Tab walks, and what each shortcut does.

use acacia_launcher::presentation::list::ProjectSort;

use super::*;
use crate::parity::create;

/// The key held for the platform's accelerator.
const ACCELERATOR: &str = if cfg!(target_os = "macos") {
    "MetaLeft"
} else {
    "ControlLeft"
};

/// The accelerator key of the other platforms.
const OTHER: &str = if cfg!(target_os = "macos") {
    "ControlLeft"
} else {
    "MetaLeft"
};

/// A launcher listing alpha, beta and gamma, sorted by name so they list in
/// that order. Sorted by when they were last opened, the order would turn on
/// whether the three were created within one second.
fn listed() -> (Fixture, [String; 3]) {
    let mut fixture = Fixture::new();
    let keys = ["alpha", "beta", "gamma"].map(|name| create(&mut fixture, name).to_string_lossy().into_owned());
    {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state.controller.sort_projects(ProjectSort::Name);
        state.revision += 1;
    }
    fixture.settle();
    (fixture, keys)
}

fn row(fixture: &Fixture, key: &str) -> acacia_ui_api::UIElementId {
    fixture.item("projects", key, "project-row")
}

fn selection(fixture: &Fixture) -> Option<String> {
    fixture
        .state()
        .controller
        .selection()
        .map(|project| project.path.to_string_lossy().into_owned())
}

/// Whether focus is on `container` or inside it.
fn focus_within(fixture: &Fixture, container: acacia_ui_api::UIElementId) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let container = document.resolve(&fixture.app.world, container).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
    let view = views.tree(document);
    std::iter::successors(document.focused_node, |&node| view.parent(node)).any(|node| node == container)
}

/// Whether focus is drawn with the focus ring.
fn ring(fixture: &Fixture) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
    let view = views.tree(document);
    document.focused_node.is_some_and(|node| {
        let style = view.style(node);
        style.outline_width > 0.0 || !style.box_shadow.is_empty()
    })
}

/// Tab walks the controls in reading order: the tabs, the list's filter and
/// sort, its actions, every row, then the selected project's actions. The
/// keys draw the focus ring, and a press focuses without it.
#[test]
fn tab_walks_the_launcher_in_reading_order() {
    let (mut fixture, keys) = listed();
    let fields = [fixture.element("project-filter")];
    let mut order: Vec<_> = ["tab-projects", "tab-settings"].map(|id| fixture.element(id)).into();
    order.extend(fields);
    order.push(fixture.element("project-sort"));
    order.extend(["import-project", "new-project"].map(|id| fixture.element(id)));
    order.push(row(&fixture, "header:Recent"));
    order.extend(keys.iter().map(|key| row(&fixture, key)));
    order.extend(["open-editor", "reveal", "more-actions"].map(|id| fixture.element(id)));
    for (step, element) in order.into_iter().enumerate() {
        fixture.press(&[], "Tab");
        assert!(fixture.focused(element), "Tab {}", step + 1);
        // A field shows focus with its border instead.
        assert_eq!(ring(&fixture), !fields.contains(&element), "Tab {}", step + 1);
    }
    fixture.press(&["ShiftLeft"], "Tab");
    assert!(fixture.focused(fixture.element("reveal")));

    // A press focuses only what takes focus on a click: the row under the
    // section header, and not a button.
    fixture.click(fixture.item("projects", "header:Recent", "section-header"));
    assert!(fixture.focused(row(&fixture, "header:Recent")));
    assert!(!ring(&fixture));
}

/// A row focus lands on is the selection, so the arrows that walk focus down
/// the list walk the selection with it, and the header leaves it alone.
#[test]
fn the_arrows_walk_focus_and_the_selection_down_the_rows() {
    let (mut fixture, keys) = listed();
    for _ in 0..8 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(row(&fixture, &keys[0])));
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[0]));
    fixture.press(&[], "ArrowDown");
    assert!(fixture.focused(row(&fixture, &keys[1])));
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[1]));
    fixture.press(&[], "ArrowUp");
    fixture.press(&[], "ArrowUp");
    assert!(fixture.focused(row(&fixture, "header:Recent")));
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[0]));
}

/// With focus on nothing the arrows step the selection, and stop at the ends.
#[test]
fn the_arrows_step_the_selection_when_focus_is_on_nothing() {
    let (mut fixture, keys) = listed();
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[2]));
    for expected in [&keys[1], &keys[0], &keys[0]] {
        fixture.press(&[], "ArrowUp");
        assert_eq!(selection(&fixture).as_ref(), Some(expected));
    }
    fixture.press(&[], "ArrowDown");
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[1]));
    fixture.press(&["ShiftLeft"], "ArrowDown");
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[1]));
}

/// Enter opens the selection from a focused row or from nowhere, and only
/// presses a focused button.
#[test]
fn enter_opens_the_selected_project() {
    let (mut fixture, keys) = listed();
    // The fixture launcher has no editor beside it, so each start fails
    // before the editor runs, and stays on the project to say why.
    let opened = |fixture: &Fixture| {
        let controller = &fixture.state().controller;
        controller
            .selection()
            .is_some_and(|project| controller.opening(&project.path).is_some())
    };
    fixture.press(&[], "Enter");
    assert!(opened(&fixture));

    for _ in 0..6 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(fixture.element("new-project")));
    fixture.press(&[], "Enter");
    assert!(fixture.state().controller.wizard().open);
    fixture.press(&[], "Escape");
    assert!(fixture.focused(fixture.element("new-project")));

    for _ in 0..2 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(row(&fixture, &keys[0])));
    fixture.press(&[], "Enter");
    assert!(opened(&fixture));
    assert_eq!(selection(&fixture).as_ref(), Some(&keys[0]));
}

/// The accelerator with N opens the sheet with focus on the name, Tab stays
/// inside it, and Escape closes it and gives focus back.
#[test]
fn the_accelerator_opens_the_sheet_and_escape_closes_it() {
    let (mut fixture, _) = listed();
    let sheet = fixture.element("new-project-sheet");
    fixture.press(&[OTHER], "KeyN");
    assert!(!fixture.state().controller.wizard().open);

    fixture.press(&[ACCELERATOR], "KeyN");
    assert!(fixture.state().controller.wizard().open);
    assert!(fixture.shows(sheet));
    assert!(fixture.focused(fixture.element("project-name")));
    for _ in 0..24 {
        fixture.press(&[], "Tab");
        assert!(focus_within(&fixture, sheet));
    }
    fixture.press(&[], "Slash");
    assert!(focus_within(&fixture, sheet));

    fixture.press(&[], "Escape");
    assert!(!fixture.state().controller.wizard().open);
    assert!(!fixture.shows(sheet));
    assert_eq!(fixture.state().status, "Create canceled");

    for _ in 0..6 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(fixture.element("new-project")));
    fixture.press(&[], "Enter");
    assert!(fixture.focused(fixture.element("project-name")));
    fixture.press(&[], "Escape");
    assert!(!fixture.state().controller.wizard().open);
    assert!(fixture.focused(fixture.element("new-project")));
}

/// `/` puts focus on the filter from anywhere on the list.
#[test]
fn slash_focuses_the_project_filter() {
    let (mut fixture, keys) = listed();
    fixture.press(&[], "Slash");
    assert!(fixture.focused(fixture.element("project-filter")));
    fixture.text("project-filter", "beta");
    assert_eq!(fixture.state().controller.list().filter, "beta");

    for _ in 0..5 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(row(&fixture, &keys[1])));
    fixture.press(&[], "Slash");
    assert!(fixture.focused(fixture.element("project-filter")));
}

/// Escape in the filter clears it and keeps focus there. Escape anywhere else
/// leaves the filter as typed.
#[test]
fn escape_clears_the_project_filter() {
    let (mut fixture, keys) = listed();
    fixture.press(&[], "Slash");
    fixture.text("project-filter", "beta");
    for _ in 0..5 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(row(&fixture, &keys[1])));
    fixture.press(&[], "Escape");
    assert_eq!(fixture.state().controller.list().filter, "beta");

    fixture.press(&[], "Slash");
    fixture.press(&[], "Escape");
    assert_eq!(fixture.state().controller.list().filter, "");
    assert_eq!(fixture.label(fixture.element("project-filter")), "");
    assert!(fixture.focused(fixture.element("project-filter")));
    assert!(fixture.shows(row(&fixture, &keys[0])));
}

/// Delete and accelerator-Backspace ask to remove or trash the selected
/// project with its legal removals, while leaving filter typing alone.
#[test]
fn delete_and_accelerator_backspace_request_legal_removals() {
    let (mut fixture, keys) = listed();
    let take_request = |fixture: &mut Fixture| {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let request = state.delete_request.take();
        state.delete_open = false;
        request
    };

    // Typing in the filter does not trigger project deletion.
    fixture.press(&[], "Slash");
    fixture.press(&[], "Delete");
    fixture.press(&[ACCELERATOR], "Backspace");
    assert!(take_request(&mut fixture).is_none());

    // Tabbing back to the project row enables Delete and accelerator-Backspace.
    for _ in 0..5 {
        fixture.press(&[], "Tab");
    }
    assert!(fixture.focused(row(&fixture, &keys[0])));
    fixture.press(&[], "Delete");
    let request = take_request(&mut fixture).unwrap();
    assert_eq!(request.path, std::path::PathBuf::from(&keys[0]));
    assert!((request.remove, request.trash) == (true, true));

    fixture.press(&[ACCELERATOR], "Backspace");
    let request = take_request(&mut fixture).unwrap();
    assert_eq!(request.path, std::path::PathBuf::from(&keys[0]));
    assert!((request.remove, request.trash) == (true, true));

    // A missing project only offers Remove from List.
    std::fs::remove_dir_all(&keys[0]).unwrap();
    fixture.refocus();
    fixture.press(&[], "Delete");
    let request = take_request(&mut fixture).unwrap();
    assert_eq!(request.path, std::path::PathBuf::from(&keys[0]));
    assert!((request.remove, request.trash) == (true, false));

    // An external present project offers both Remove from List and Move to Trash.
    let outside = fixture.directory.path().join("outside");
    {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let root = state.controller.project_root().to_owned();
        state.controller.change_project_root(outside).unwrap();
        let external = state.controller.create("external").unwrap().path;
        state.controller.change_project_root(root).unwrap();
        state.controller.register(external.clone()).unwrap();
        state.revision += 1;
    }
    fixture.settle();
    fixture.press(&[ACCELERATOR], "Backspace");
    let request = take_request(&mut fixture).unwrap();
    assert!((request.remove, request.trash) == (true, true));
}
