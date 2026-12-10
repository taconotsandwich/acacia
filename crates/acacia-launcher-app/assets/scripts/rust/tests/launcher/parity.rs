//! What the Slint launcher shows and does after each action, checked on the
//! authored launcher.

use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_launcher_ui::state::FolderTarget;

use super::*;

pub(crate) fn create(fixture: &mut Fixture, name: &str) -> PathBuf {
    let path = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state.controller.start_create().unwrap();
        let path = state.controller.create(name).unwrap().path;
        state.revision += 1;
        path
    };
    fixture.settle();
    path
}

pub(crate) fn select(fixture: &mut Fixture, path: &Path) {
    fixture.click(fixture.item("projects", path.to_str().unwrap(), "project-card"));
}

fn has_class(fixture: &Fixture, element: acacia_ui_api::UiElementId, class: &str) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let mounted = store.get(fixture.canvas).unwrap();
    let node = mounted.resolve(element).unwrap();
    mounted.view().classes(node).iter().any(|token| token == class)
}

fn input(fixture: &Fixture, id: &str) -> String {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_text(store.get(fixture.canvas).unwrap(), fixture.element(id)).unwrap()
}

/// The inspector says why an action is off only while one is: not with
/// nothing selected, which it says instead, nor for a valid project.
#[test]
fn the_action_reason_shows_only_while_an_action_is_off() {
    let mut fixture = Fixture::new();
    let reason = fixture.element("action-reason");
    assert!(!fixture.shows(reason), "nothing selected");
    assert!(fixture.shows(fixture.element("no-selection")));
    let first = create(&mut fixture, "first");
    select(&mut fixture, &first);
    assert!(!fixture.shows(reason), "valid selection");
    assert!(!fixture.shows(fixture.element("no-selection")));
    fs::rename(&first, fixture.directory.path().join("gone")).unwrap();
    fixture.refocus();
    select(&mut fixture, &first);
    assert!(fixture.shows(reason), "missing selection");
}

/// Slint outlines a project name it cannot create and warns in the caption
/// below the form while the name cannot be created or the last create failed.
#[test]
fn create_form_warns_about_a_bad_name_and_a_failed_create() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    let caption = fixture.element("create-caption");
    let name_box = fixture.element("name-box");
    assert!(has_class(&fixture, caption, "warn"));
    assert!(has_class(&fixture, name_box, "is-invalid"));
    fixture.text("project-name", "valid-name");
    assert!(!has_class(&fixture, caption, "warn"));
    assert!(!has_class(&fixture, name_box, "is-invalid"));
    fixture.text("project-name", "Invalid Name");
    assert!(has_class(&fixture, caption, "warn"));
    assert!(has_class(&fixture, name_box, "is-invalid"));
    // The folder appears after the form last looked, so the create fails.
    fixture.text("project-name", "late-folder");
    std::fs::create_dir_all(fixture.directory.path().join("projects/late-folder")).unwrap();
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().create_error.is_empty());
    assert!(has_class(&fixture, caption, "warn"));
}

/// Slint redraws the project list after a selection, and the redraw puts the
/// project root back in its field. Apply stays off while the field names no
/// folder, and the caption under it says why.
#[test]
fn root_field_returns_to_the_project_root_when_the_list_is_redrawn() {
    let mut fixture = Fixture::new();
    let root = fixture.directory.path().join("projects").display().to_string();
    let first = create(&mut fixture, "first");
    fixture.text("root-input", "/somewhere/else");
    select(&mut fixture, &first);
    assert_eq!(fixture.state().project_root_input, root);
    assert_eq!(input(&fixture, "root-input"), root);
    fixture.click(fixture.element("tab-settings"));
    let caption = fixture.element("root-caption");
    assert!(fixture.disabled(fixture.element("apply-root")), "unchanged");
    assert_eq!(fixture.label(caption), "New projects are created here");
    fixture.text("root-input", "");
    assert!(fixture.disabled(fixture.element("apply-root")), "empty");
    assert!(has_class(&fixture, fixture.element("root-box"), "is-invalid"));
    assert!(has_class(&fixture, caption, "warn"));
    assert_eq!(fixture.label(caption), "Enter the folder new projects go in");
    let elsewhere = fixture.directory.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fixture.text("root-input", elsewhere.to_str().unwrap());
    assert!(!fixture.disabled(fixture.element("apply-root")), "a new folder");
    assert!(!has_class(&fixture, caption, "warn"));
    assert_eq!(fixture.label(caption), "Apply to create new projects here");
}

/// Slint rescans the projects after Add Existing even when the add fails, and
/// Import does the same.
#[test]
fn a_failed_import_still_rescans_the_projects() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let renamed = fixture.directory.path().join("projects/renamed");
    fs::rename(&first, &renamed).unwrap();
    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .folder_result(FolderTarget::Import, Some(first));
    fixture.settle();
    let status = fixture.state().status.clone();
    assert!(status.starts_with("Import failed:"), "{status}");
    assert!(
        fixture
            .state()
            .controller
            .projects()
            .iter()
            .any(|project| project.path == renamed)
    );
}

/// A Slint project card fills while selected and dims a missing project.
#[test]
fn project_cards_show_selection_and_validity() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let second = create(&mut fixture, "second");
    select(&mut fixture, &first);
    let key = |path: &Path| path.to_str().unwrap().to_owned();
    let card = |fixture: &Fixture, path: &Path, id: &str| fixture.item("projects", &key(path), id);
    assert!(has_class(
        &fixture,
        card(&fixture, &first, "project-card"),
        "is-selected"
    ));
    assert!(!has_class(
        &fixture,
        card(&fixture, &second, "project-card"),
        "is-selected"
    ));
    assert!(!has_class(&fixture, card(&fixture, &first, "card-body"), "is-invalid"));
    fs::rename(&second, fixture.directory.path().join("gone")).unwrap();
    fixture.refocus();
    assert!(has_class(&fixture, card(&fixture, &second, "card-body"), "is-missing"));
    assert!(!has_class(&fixture, card(&fixture, &first, "card-body"), "is-invalid"));
}

#[test]
fn launcher_surfaces_use_borderless_obsidian_tokens_without_legacy_grays() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let second = create(&mut fixture, "second");
    select(&mut fixture, &first);
    let selected = fixture.item("projects", first.to_str().unwrap(), "project-card");
    let unselected = fixture.item("projects", second.to_str().unwrap(), "project-card");

    let store = fixture.app.world.resource::<UiDocumentStore>();
    let mounted = store.get(fixture.canvas).unwrap();
    let near_rgb = |node, rgb: [u8; 3], label: &str| {
        let color = mounted.style(node).background_color;
        let expected = rgb.map(|c| f32::from(c) / 255.0);
        let actual = [color.r, color.g, color.b, color.a];
        assert!(
            actual
                .iter()
                .zip([expected[0], expected[1], expected[2], 1.0])
                .all(|(channel, want)| (channel - want).abs() < 0.002),
            "{label}: expected {rgb:?}, got {actual:?}"
        );
    };

    let launcher = mounted.dom().query_selector("#launcher").unwrap();
    let top_bar = mounted.dom().query_selector(".top-bar").unwrap();
    let toolbar = mounted.dom().query_selector("#project-toolbar").unwrap();
    let project_list = mounted.dom().query_selector("#project-list").unwrap();
    let details = mounted.dom().query_selector(".details").unwrap();
    let subpanel = mounted.dom().query_selector(".details .subpanel").unwrap();
    let status = mounted.dom().query_selector(".status").unwrap();
    let filter_box = mounted
        .dom()
        .query_selector("#project-toolbar > .field-search")
        .unwrap();
    let filter_kbd = mounted.dom().query_selector("#filter-kbd").unwrap();

    near_rgb(launcher, [0x0d, 0x0e, 0x12], "#launcher");
    assert_eq!(mounted.style(top_bar).background_color.a, 0.0, ".top-bar");
    near_rgb(toolbar, [0x21, 0x23, 0x2b], "#project-toolbar");
    near_rgb(project_list, [0x1a, 0x1b, 0x22], "#project-list");
    near_rgb(details, [0x1a, 0x1b, 0x22], ".details");
    near_rgb(subpanel, [0x23, 0x25, 0x2e], ".subpanel");
    near_rgb(status, [0x0d, 0x0e, 0x12], ".status");
    near_rgb(filter_box, [0x13, 0x14, 0x1a], ".filter-box");
    assert_eq!(mounted.style(toolbar).border_radius.top_left.resolve(0.0), 8.0);
    assert_eq!(mounted.style(project_list).border_radius.top_left.resolve(0.0), 8.0);
    assert_eq!(mounted.style(details).border_radius.top_left.resolve(0.0), 8.0);
    assert!(mounted.is_visible_at(filter_kbd));
    let selected_color = mounted.style(mounted.resolve(selected).unwrap()).background_color;
    assert!(
        (selected_color.r - 110.0 / 255.0).abs() < 0.002
            && (selected_color.g - 148.0 / 255.0).abs() < 0.002
            && (selected_color.b - 204.0 / 255.0).abs() < 0.002
            && (selected_color.a - 0.20).abs() < 0.002,
        "selected card: {selected_color:?}"
    );
    assert_eq!(
        mounted.style(mounted.resolve(unselected).unwrap()).background_color.a,
        0.0,
        "unselected card"
    );

    for (selector, node) in [
        (".top-bar", top_bar),
        ("#project-toolbar", toolbar),
        ("#project-list", project_list),
        (".details", details),
        (".status", status),
    ] {
        assert_eq!(mounted.style(node).border_width.top.resolve(0.0), 0.0, "{selector}");
    }
    let legacy: [[u8; 3]; 5] = [
        [0x0a, 0x0a, 0x0a],
        [0x11, 0x11, 0x11],
        [0x34, 0x34, 0x34],
        [0x50, 0x50, 0x50],
        [0x00, 0x78, 0xd4],
    ];
    for node in 0..mounted.view().len() as u32 {
        let style = mounted.style(node);
        let mut paints = Vec::new();
        if style.background_color.a > 0.0 {
            paints.push(("background", style.background_color));
        }
        if style.border_width.top.resolve(0.0) > 0.0 && style.border_color.top.a > 0.0 {
            paints.push(("border", style.border_color.top));
        }
        for (kind, color) in paints {
            for rgb in legacy {
                let expected = rgb.map(|c| f32::from(c) / 255.0);
                let matches = [color.r, color.g, color.b]
                    .iter()
                    .zip(expected)
                    .all(|(channel, want)| (channel - want).abs() < 0.002);
                assert!(!matches, "node {node} {kind} retained legacy color {rgb:02x?}");
            }
        }
    }
}
