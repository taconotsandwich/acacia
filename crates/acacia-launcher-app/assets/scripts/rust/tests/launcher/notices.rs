//! The notices across the top of the project list: what the launcher found
//! wrong at start, and what it cannot do because of it.

use std::path::PathBuf;

use acacia_launcher::LauncherError;
use acacia_launcher::presentation::notices;
use acacia_launcher::store::SetAside;
use acacia_launcher_ui::state::{FolderTarget, Tab};

use super::*;
use crate::parity::{create, select};

fn tell(fixture: &mut Fixture, notice: notices::Notice) {
    fixture.app.world.resource_mut::<LauncherState>().tell(notice);
    fixture.settle();
}

fn notice(fixture: &Fixture, key: &str, id: &str) -> acacia_ui_api::UIElementId {
    fixture.item("notices", key, id)
}

#[test]
fn a_file_set_aside_at_start_is_told_until_it_is_dismissed() {
    let mut fixture = Fixture::new();
    assert!(!fixture.shows(fixture.element("notices")));

    let entry = SetAside {
        file: PathBuf::from("/data/launcher.toml"),
        moved_to: PathBuf::from("/data/launcher.toml.unreadable-20261128-021500"),
        error: "expected `=`".into(),
    };
    tell(&mut fixture, notices::set_aside(&entry));

    assert!(fixture.shows(fixture.element("notices")));
    assert_eq!(
        fixture.label(notice(&fixture, "notice:1", "notice-text")),
        "Couldn't read launcher.toml (expected `=`). Set it aside as \
         launcher.toml.unreadable-20261128-021500 and started fresh."
    );
    assert!(fixture.has_class(notice(&fixture, "notice:1", "notice"), "banner-warn"));
    assert!(fixture.shows(notice(&fixture, "notice:1", "notice-action")));
    assert!(fixture.shows(notice(&fixture, "notice:1", "dismiss-notice")));

    fixture.click(notice(&fixture, "notice:1", "dismiss-notice"));

    assert!(!fixture.shows(fixture.element("notices")));
}

#[test]
fn without_an_editor_no_project_opens_and_the_notice_stays() {
    let mut fixture = Fixture::new();
    let path = create(&mut fixture, "demo");
    {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state.open_blocked = Some("No editor found at /apps/acacia-editor".into());
    }
    tell(
        &mut fixture,
        notices::editor_problem(&LauncherError::EditorNotFound("/apps/acacia-editor".into())),
    );
    select(&mut fixture, &path);

    assert!(fixture.has_class(notice(&fixture, "notice:1", "notice"), "banner-error"));
    assert!(!fixture.shows(notice(&fixture, "notice:1", "dismiss-notice")));
    assert!(!fixture.shows(notice(&fixture, "notice:1", "notice-action")));
    assert!(fixture.disabled(fixture.element("open-editor")));
    assert_eq!(
        fixture.label(fixture.element("action-reason")),
        "No editor found at /apps/acacia-editor"
    );

    // Return on the selection asks too, and is told the same.
    fixture.press(&[], "Enter");
    assert_eq!(fixture.state().status, "No editor found at /apps/acacia-editor");
    assert!(fixture.state().controller.opening(&path).is_none());
}

#[test]
fn a_missing_projects_folder_is_told_while_it_is_missing_and_leads_to_settings() {
    let mut fixture = Fixture::new();
    create(&mut fixture, "demo");
    assert!(!fixture.shows(fixture.element("notices")));

    let root = fixture.state().controller.project_root().to_owned();
    std::fs::remove_dir_all(&root).unwrap();
    fixture.refocus();

    assert!(fixture.shows(fixture.element("notices")));
    assert_eq!(
        fixture.label(notice(&fixture, "root", "notice-text")),
        format!("Projects folder not found: {}", root.display())
    );
    assert!(!fixture.shows(notice(&fixture, "root", "dismiss-notice")));
    assert_eq!(fixture.label(notice(&fixture, "root", "notice-action-label")), "Change");

    fixture.click(notice(&fixture, "root", "notice-action"));
    assert_eq!(fixture.state().tab, Tab::Settings);

    std::fs::create_dir_all(&root).unwrap();
    fixture.click(fixture.element("tab-projects"));
    fixture.refocus();
    assert!(!fixture.shows(fixture.element("notices")));
}

#[test]
fn importing_a_folder_that_is_not_a_project_says_so_until_dismissed() {
    let mut fixture = Fixture::new();
    let plain = fixture.directory.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .folder_result(FolderTarget::Import, Some(plain.clone()));
    fixture.settle();

    assert_eq!(
        fixture.label(notice(&fixture, "notice:1", "notice-text")),
        format!("Not an Acacia project: {} has no acacia.toml", plain.display())
    );
    fixture.click(notice(&fixture, "notice:1", "dismiss-notice"));
    assert!(!fixture.shows(fixture.element("notices")));
}

#[test]
fn a_crashed_editor_is_told_on_its_row_and_in_the_inspector_until_dismissed() {
    let mut fixture = Fixture::new();
    let path = create(&mut fixture, "demo");
    select(&mut fixture, &path);
    let key = path.to_string_lossy().into_owned();
    let subtitle = |fixture: &Fixture| fixture.label(fixture.item("projects", &key, "card-subtitle"));
    let failed = |fixture: &Fixture| fixture.has_class(fixture.item("projects", &key, "status-dot"), "is-failed");
    let before = subtitle(&fixture);

    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .tell_project(&path, notices::editor_crashed("demo", "signal 11", None));
    fixture.settle();

    let told = "The editor for demo quit unexpectedly (signal 11)";
    assert_eq!(subtitle(&fixture), told);
    assert!(failed(&fixture));
    let inspector = |id: &str| fixture.item("project-notices", "project", id);
    assert_eq!(fixture.label(inspector("notice-text")), told);
    assert!(fixture.has_class(inspector("notice"), "banner-error"));

    fixture.click(inspector("dismiss-notice"));

    assert!(!fixture.shows(fixture.element("project-notices")));
    assert_eq!(subtitle(&fixture), before);
    assert!(!failed(&fixture));
}
