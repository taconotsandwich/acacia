//! The details pane: the selected project's checks and packages, the folder
//! picker and the icon buttons' hints.

use std::path::PathBuf;

use acacia_launcher_ui::state::FolderTarget;

use super::*;
use crate::parity::{create, select};

#[test]
fn folder_picker_result_updates_the_authored_form_and_survives_document_reload() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("browse-external"));
    assert!(matches!(fixture.state().folder_request, Some(FolderTarget::External)));
    assert!(fixture.state().folder_open);
    let external = fixture.directory.path().join("external");
    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .folder_result(FolderTarget::External, Some(external.clone()));
    fixture.settle();
    fixture.reload_document();
    let store = fixture.app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(fixture.canvas).unwrap(), fixture.element("external-path"))
            .unwrap(),
        external.to_str().unwrap()
    );
    assert!(!fixture.state().folder_open);
}

/// Slint's icon buttons say what they do while the pointer rests on them, and
/// a package card's button says whether it adds or removes its package.
#[test]
fn icon_buttons_say_what_they_do() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.hint(fixture.element("browse-external")).as_deref(),
        Some("Browse for folder")
    );
    let project = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let project = state.controller.create("first").unwrap();
        state.revision += 1;
        project.path
    };
    fixture.settle();
    fixture.click(fixture.item("projects", project.to_str().unwrap(), "project-card"));
    assert_eq!(
        fixture.hint(fixture.element("reveal")).as_deref(),
        Some("Reveal in Finder")
    );
    fixture.click(fixture.element("new-project"));
    let row = fixture
        .state()
        .controller
        .wizard()
        .rows()
        .into_iter()
        .find(|row| !row.is_header && row.editable && row.action == "Add")
        .unwrap();
    fixture.text("package-filter", &row.id);
    let toggle = fixture.item("packages", &row.id, "package-toggle");
    assert_eq!(fixture.hint(toggle).as_deref(), Some("Add package"));
    fixture.click(toggle);
    assert_eq!(fixture.hint(toggle).as_deref(), Some("Remove package"));
}

/// Write a project named `name` into the launcher's project root, naming
/// engine `version` and enabling `packages`, and come back to the window so
/// the launcher rescans.
fn write_project(fixture: &mut Fixture, name: &str, version: &str, packages: &[&str]) -> PathBuf {
    let path = fixture.directory.path().join("projects").join(name);
    std::fs::create_dir_all(&path).unwrap();
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        path.join("acacia.toml"),
        format!(
            "[project]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[engine]\nversion = \
             \"{version}\"\n\n[engine.packages]\nenabled = [{enabled}]\n"
        ),
    )
    .unwrap();
    fixture.refocus();
    path
}

fn check(fixture: &Fixture, index: usize, id: &str) -> acacia_ui_api::UiElementId {
    fixture.item("checks", &format!("check:{index}"), id)
}

#[test]
fn the_inspector_lists_the_selected_projects_checks() {
    let mut fixture = Fixture::new();
    assert!(!fixture.shows(fixture.element("project-facts")));
    let path = write_project(&mut fixture, "older", "0.0.1-other", &[]);
    select(&mut fixture, &path);
    assert!(fixture.shows(fixture.element("project-facts")));
    assert!(fixture.shows(fixture.element("checks")));
    // Every check has a row, the ones that pass included.
    assert_eq!(fixture.label(check(&fixture, 0, "check-title")), "Folder");
    assert_eq!(fixture.label(check(&fixture, 0, "check-glyph")), "✓");
    assert!(fixture.has_class(check(&fixture, 0, "check-row"), "pass"));
    assert_eq!(fixture.label(check(&fixture, 1, "check-title")), "Manifest");
    assert_eq!(
        fixture.label(check(&fixture, 2, "check-title")),
        "Engine version differs"
    );
    assert_eq!(
        fixture.label(check(&fixture, 2, "check-detail")),
        format!(
            "The project names engine 0.0.1-other; this engine is {}.",
            acacia_engine_identity::ENGINE_VERSION
        )
    );
    assert_eq!(fixture.label(check(&fixture, 3, "check-title")), "Packages");
    assert_eq!(fixture.label(check(&fixture, 4, "check-title")), "No platform target");
    for index in [2, 4] {
        assert!(fixture.has_class(check(&fixture, index, "check-row"), "warn"));
        assert_eq!(fixture.label(check(&fixture, index, "check-glyph")), "⚠");
    }
    // Each check is tall enough for its title and its wrapped detail, and the
    // second starts below the first.
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let rect = |element| acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, element).unwrap();
    let (first, second) = (
        rect(check(&fixture, 2, "check-row")),
        rect(check(&fixture, 3, "check-row")),
    );
    let detail = rect(check(&fixture, 2, "check-detail"));
    assert!(detail.height.get() >= 28.0, "{detail:?}");
    assert!(first.y + first.height.get() <= second.y, "{first:?} {second:?}");
    // Neither check stops the editor opening the project.
    assert!(fixture.state().controller.selection().unwrap().valid);
    assert_eq!(fixture.label(fixture.element("detail-engine")), "0.0.1-other");
    assert_eq!(fixture.label(fixture.element("detail-targets")), "None");
    // Warnings turn no action off. A project in the project root can only go
    // to the Trash.
    assert!(!fixture.shows(fixture.element("action-reason")));
    assert!(!fixture.disabled(fixture.element("open-editor")));
    assert!(fixture.disabled(fixture.element("remove-project")));
    assert!(!fixture.disabled(fixture.element("trash-project")));
}

/// A check that stops the editor opening the project turns Open off, and the
/// inspector says which check it is under the actions.
#[test]
fn a_blocking_check_turns_open_off_and_says_why() {
    let mut fixture = Fixture::new();
    let path = write_project(&mut fixture, "broken", acacia_engine_identity::ENGINE_VERSION, &[]);
    std::fs::write(path.join("acacia.toml"), "[project\n").unwrap();
    fixture.refocus();
    select(&mut fixture, &path);
    let project = fixture.state().controller.selection().unwrap().clone();
    let check = project.checks.iter().find(|check| check.blocks_open()).unwrap();
    assert!(fixture.disabled(fixture.element("open-editor")));
    assert!(fixture.shows(fixture.element("action-reason")));
    assert_eq!(
        fixture.label(fixture.element("action-reason")),
        format!("{}: {}", check.title(), check.detail())
    );
}

/// While an editor has the project open, it is not opened a second time and
/// neither removal is offered, and the inspector says to close the editor
/// first.
#[test]
fn an_open_project_cannot_be_opened_again_or_removed_until_its_editor_closes() {
    let mut fixture = Fixture::with(engine(false), &["open"]);
    let path = create(&mut fixture, "open");
    fixture.refocus();
    select(&mut fixture, &path);
    assert!(fixture.disabled(fixture.element("open-editor")));
    assert!(fixture.disabled(fixture.element("remove-project")));
    assert!(fixture.disabled(fixture.element("trash-project")));
    assert_eq!(
        fixture.label(fixture.element("action-reason")),
        "Open in editor. Close it there to open it again, remove or trash it"
    );
}

#[test]
fn a_missing_folder_is_an_error_the_project_can_only_leave_the_list_for() {
    let mut fixture = Fixture::new();
    let path = create(&mut fixture, "gone");
    std::fs::remove_dir_all(&path).unwrap();
    fixture.refocus();
    select(&mut fixture, &path);
    assert_eq!(fixture.label(check(&fixture, 0, "check-title")), "Folder missing");
    assert!(fixture.has_class(check(&fixture, 0, "check-row"), "fail"));
    assert_eq!(fixture.label(check(&fixture, 0, "check-glyph")), "✕");
    for index in 1..5 {
        assert!(fixture.has_class(check(&fixture, index, "check-row"), "skipped"));
        assert_eq!(
            fixture.label(check(&fixture, index, "check-detail")),
            "Not checked while the folder is missing."
        );
    }
    assert_eq!(fixture.label(fixture.element("detail-engine")), "Unknown");
    // Remove from List takes Open's place, and Reveal is off.
    assert!(!fixture.shows(fixture.element("open-editor")));
    assert!(fixture.shows(fixture.element("remove-missing")));
    assert!(fixture.disabled(fixture.element("reveal")));
    assert!(!fixture.disabled(fixture.element("remove-project")));
    assert!(fixture.disabled(fixture.element("trash-project")));
    assert_eq!(
        fixture.label(fixture.element("action-reason")),
        "Folder not found, so it cannot be opened or revealed"
    );
}

#[test]
fn a_clean_project_passes_and_shows_its_packages_as_chips() {
    let mut fixture = Fixture::new();
    let platform = acacia_engine_packages::host_platform_package_id();
    let path = write_project(
        &mut fixture,
        "clean",
        acacia_engine_identity::ENGINE_VERSION,
        &[platform],
    );
    select(&mut fixture, &path);
    for index in 0..5 {
        assert_eq!(fixture.label(check(&fixture, index, "check-glyph")), "✓");
        assert!(fixture.has_class(check(&fixture, index, "check-row"), "pass"));
    }
    assert_ne!(fixture.label(fixture.element("detail-targets")), "None");
    let packages = fixture.state().controller.selection().unwrap().engine_packages.clone();
    assert!(packages.len() <= 6, "{packages:?}");
    assert_eq!(
        fixture.label(fixture.element("packages-title")),
        format!("Packages · {}", packages.len())
    );
    let dependency = packages.iter().find(|package| *package != platform).unwrap();
    let chip = |package: &str| fixture.item("package-chips", package, "package-chip");
    assert!(fixture.has_class(chip(platform), "requested"));
    assert!(!fixture.has_class(chip(dependency), "requested"));
    // The chips wrap inside the inspector instead of running past it.
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let rect = |element| acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, element).unwrap();
    let details = rect(fixture.element("details"));
    for package in &packages {
        let chip = rect(chip(package));
        assert_eq!(
            fixture.label(fixture.item("package-chips", package, "package-chip")),
            *package
        );
        assert!(chip.x >= details.x, "{package}: {chip:?}");
        assert!(
            chip.x + chip.width.get() <= details.x + details.width.get(),
            "{package}: {chip:?}"
        );
    }
}

/// Past six packages the inspector shows the ones the project asks for and
/// folds the rest into one chip that counts them and names them in its hint.
#[test]
fn many_packages_fold_into_a_chip_that_names_the_rest() {
    let mut fixture = Fixture::new();
    let platform = acacia_engine_packages::host_platform_package_id();
    let mut requested = vec![platform];
    requested.extend(
        [
            "acacia-platform-web",
            "acacia-platform-android",
            "acacia-platform-ios",
            "acacia-platform-windows",
            "acacia-platform-linux",
            "acacia-platform-bare",
        ]
        .into_iter()
        .filter(|package| *package != platform),
    );
    let path = write_project(
        &mut fixture,
        "everywhere",
        acacia_engine_identity::ENGINE_VERSION,
        &requested,
    );
    select(&mut fixture, &path);
    let packages = fixture.state().controller.selection().unwrap().engine_packages.clone();
    assert!(packages.len() > 6, "{packages:?}");
    assert_eq!(
        fixture.label(fixture.element("packages-title")),
        format!("Packages · {}", packages.len())
    );
    let more = fixture.item("package-chips", "more", "package-chip");
    assert_eq!(fixture.label(more), format!("+{}", packages.len() - 6));
    let hint = fixture.hint(more).unwrap();
    let rest: Vec<&str> = hint.split(", ").collect();
    assert_eq!(rest.len(), packages.len() - 6, "{hint}");
    let shown: Vec<&String> = packages
        .iter()
        .filter(|package| !rest.contains(&package.as_str()))
        .collect();
    assert_eq!(shown.len(), 6, "{hint}");
    for package in shown {
        let chip = fixture.item("package-chips", package, "package-chip");
        assert_eq!(fixture.label(chip), *package);
        assert!(fixture.has_class(chip, "requested"), "{package}");
        assert_eq!(fixture.hint(chip), None, "{package}");
    }
}
