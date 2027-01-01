//! The startup progress panel, fed by the snapshot an editor writes while it
//! opens its project.

use std::path::Path;
use std::time::{Duration, Instant};

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::startup::report::StartupReport;
use acacia_editor_protocol::startup::{StartupEvent, StartupStep};
use acacia_launcher::launch::progress::OpeningProgress;

use super::*;
use crate::parity::{create, select};

/// The test in the place of an editor opening a project: it holds the
/// project's lock until it is dropped, and reports its start.
struct TestEditor {
    report: StartupReport,
    _lock: EditorLock,
}

fn editor(fixture: &Fixture, project: &Path) -> TestEditor {
    let store = LauncherStore::at(fixture.directory.path().join("user-data"));
    TestEditor {
        _lock: EditorLock::acquire(project, HostMode::Live).unwrap(),
        report: StartupReport::to_dir(store.startup_files(project), std::process::id()).unwrap(),
    }
}

fn step(step: StartupStep, detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: detail.into(),
    }
}

/// Rescan, which follows the editors already running on listed projects.
fn rescan(fixture: &mut Fixture) {
    let mut state = fixture.app.world.resource_mut::<LauncherState>();
    state.controller.refresh();
    state.revision += 1;
}

/// Run frames until the start of the editor opening `project` gets to where
/// `done` says, then let the view catch up.
fn follow_until(fixture: &mut Fixture, project: &Path, done: impl Fn(&OpeningProgress) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !fixture
        .state()
        .controller
        .opening(project)
        .is_some_and(|progress| done(&progress))
    {
        assert!(Instant::now() < deadline, "the start never got there");
        fixture.app.update();
        std::thread::sleep(Duration::from_millis(20));
    }
    fixture.settle();
}

fn number(fixture: &Fixture, element: Entity) -> f64 {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_number(&fixture.app.world, store.get(fixture.canvas).unwrap(), element).unwrap()
}

fn enabled(fixture: &Fixture, element: Entity) -> bool {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&fixture.app.world);
    !views
        .tree(document)
        .is_disabled(document.resolve(&fixture.app.world, element).unwrap())
}

fn text(fixture: &Fixture, id: &str) -> String {
    fixture.label(fixture.element(id))
}

fn step_row(fixture: &Fixture, index: usize, id: &str) -> Entity {
    fixture.item("startup-steps", &format!("step:{index}"), id)
}

fn segment(fixture: &Fixture, index: usize, id: &str) -> Entity {
    fixture.item("opening-segments", &format!("segment:{index}"), id)
}

fn segment_grow_and_width(fixture: &Fixture, index: usize) -> (f32, f32) {
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let node = document
        .resolve(&fixture.app.world, segment(fixture, index, "segment"))
        .unwrap();
    (
        document.style(&fixture.app.world, node).flex_grow,
        document.layout_rect(&fixture.app.world, node).unwrap().width(),
    )
}

#[test]
fn an_editor_still_opening_shows_each_step_the_item_it_is_on_and_how_it_failed() {
    let mut fixture = Fixture::new();
    let project = create(&mut fixture, "demo");
    let key = project.to_str().unwrap().to_owned();
    let editor = editor(&fixture, &project);
    for event in [
        step(StartupStep::Boot, "Metal"),
        step(StartupStep::Packages, ""),
        step(StartupStep::Project, ""),
        step(StartupStep::Import, "first import on this machine"),
        StartupEvent::Item {
            done: 2,
            total: Some(4),
            label: "assets/rock.png".into(),
        },
    ] {
        editor.report.record(event);
    }
    rescan(&mut fixture);
    follow_until(&mut fixture, &project, |progress| progress.item().is_some());
    select(&mut fixture, &project);

    assert!(fixture.shows(fixture.element("opening-pane")));
    assert!(!fixture.shows(fixture.element("inspector-pane")));
    assert_eq!(text(&fixture, "opening-heading"), "Opening demo");
    assert!(text(&fixture, "opening-elapsed").starts_with("0:0"));
    // Without a last start there is no time left to tell.
    assert_eq!(text(&fixture, "opening-summary"), "Step 4 of 9");
    let bar_width = {
        let store = fixture.app.world.resource::<UIDocumentStore>();
        let document = store.get(fixture.canvas).unwrap();
        let node = document
            .resolve(&fixture.app.world, fixture.element("opening-segments"))
            .unwrap();
        document.layout_rect(&fixture.app.world, node).unwrap().width()
    };
    let mut widths = Vec::new();
    for index in 0..9 {
        let (grow, width) = segment_grow_and_width(&fixture, index);
        assert_eq!(grow, 1.0, "segment {index} flex-grow");
        assert!(width > 0.0, "segment {index} width {width}");
        widths.push(width);
    }
    let gap_total = 8.0 * 2.0;
    assert_eq!(widths.iter().sum::<f32>() + gap_total, bar_width);
    // Each segment grows from nothing by its factor's share of the free
    // space, one ninth of it, and keeps the fraction.
    let share = (bar_width - gap_total) * (1.0 / 9.0);
    for (index, width) in widths.iter().enumerate() {
        assert_eq!(*width, share, "segment {index} is not an even ninth");
    }
    for (index, state) in [
        (0, "is-done"),
        (2, "is-done"),
        (3, "is-running"),
        (4, "is-pending"),
        (8, "is-pending"),
    ] {
        assert!(
            fixture.has_class(step_row(&fixture, index, "startup-step"), state),
            "step {index} is {state}"
        );
        assert!(
            fixture.has_class(segment(&fixture, index, "segment-fill"), state),
            "segment {index} is {state}"
        );
    }
    assert_eq!(fixture.label(step_row(&fixture, 0, "step-title")), "Start editor");
    assert_eq!(fixture.label(step_row(&fixture, 4, "step-elapsed")), "");
    assert!(fixture.shows(fixture.element("opening-current")));
    assert_eq!(text(&fixture, "current-title"), "Import assets");
    assert_eq!(text(&fixture, "current-detail"), "first import on this machine");
    assert_eq!(text(&fixture, "current-count"), "2 / 4");
    assert_eq!(text(&fixture, "current-item"), "assets/rock.png");
    assert!(fixture.shows(fixture.element("current-bar")));
    assert!(!fixture.shows(fixture.element("current-busy")));
    assert!((number(&fixture, fixture.element("current-bar")) - 0.5).abs() < 1e-4);
    // An editor an earlier launcher started is followed, not cancelled.
    assert!(fixture.shows(fixture.element("opening-attached")));
    assert!(!fixture.shows(fixture.element("cancel-opening")));
    assert!(!fixture.shows(fixture.element("opening-failure")));
    assert!(!fixture.shows(fixture.element("retry-opening")));
    let card = fixture.item("projects", &key, "card-progress");
    assert!(fixture.shows(card));
    assert!((number(&fixture, card) - 3.5 / 9.0).abs() < 1e-4);
    assert_eq!(
        fixture.label(fixture.item("projects", &key, "card-subtitle")),
        "Step 4/9 · Import assets 2 / 4"
    );
    assert!(
        fixture
            .label(fixture.item("projects", &key, "card-status"))
            .starts_with("0:0")
    );
    let dot = fixture.item("projects", &key, "status-dot");
    assert!(fixture.has_class(dot, "is-opening"));
    // The status bar says how fresh the editor's word is while it opens.
    assert!(
        text(&fixture, "status-detail").starts_with("last update "),
        "{}",
        text(&fixture, "status-detail")
    );

    editor.report.record(StartupEvent::Failed {
        reason: "the asset database could not be opened".into(),
    });
    follow_until(&mut fixture, &project, |progress| progress.outcome.is_some());

    assert_eq!(text(&fixture, "opening-heading"), "The project did not open");
    assert!(fixture.has_class(step_row(&fixture, 3, "startup-step"), "is-failed"));
    assert!(fixture.has_class(segment(&fixture, 3, "segment-fill"), "is-failed"));
    assert_eq!(
        text(&fixture, "failure-reason"),
        "the asset database could not be opened"
    );
    assert_eq!(text(&fixture, "failure-at"), "Failed at step 4 of 9: Import assets");
    assert!(fixture.shows(fixture.element("opening-segments")));
    assert!(fixture.shows(fixture.element("startup-steps-box")));
    assert!(!fixture.shows(fixture.element("failure-log")));
    assert_eq!(text(&fixture, "status-detail"), "");
    assert!(!fixture.shows(fixture.element("opening-summary")));
    assert!(!fixture.shows(fixture.element("opening-current")));
    assert!(!fixture.shows(fixture.element("opening-attached")));
    // The failed editor still runs, and this launcher did not start it.
    assert!(!fixture.shows(fixture.element("stop-editor")));
    assert_eq!(
        text(&fixture, "retry-blocked"),
        "The editor of this start is still running"
    );
    assert!(fixture.shows(fixture.element("retry-opening")));
    assert!(!enabled(&fixture, fixture.element("retry-opening")));
    assert!(fixture.shows(fixture.element("dismiss-opening")));
    assert!(fixture.has_class(dot, "is-failed"));
    assert_eq!(
        fixture.label(fixture.item("projects", &key, "card-subtitle")),
        "The project did not open"
    );
    assert_eq!(fixture.state().status, "");

    drop(editor);
    follow_until(&mut fixture, &project, |progress| progress.exited);

    assert!(!fixture.shows(fixture.element("retry-blocked")));
    assert!(enabled(&fixture, fixture.element("retry-opening")));

    fixture.click(fixture.element("dismiss-opening"));

    assert!(fixture.state().controller.opening(&project).is_none());
    assert!(fixture.shows(fixture.element("inspector-pane")));
    assert!(!fixture.shows(fixture.element("opening-pane")));
    assert!(!fixture.shows(fixture.item("projects", &key, "card-progress")));
}

#[test]
fn an_editor_that_could_not_start_says_why_and_can_be_tried_again() {
    let mut fixture = Fixture::new();
    let project = create(&mut fixture, "demo");
    select(&mut fixture, &project);
    let key = project.to_str().unwrap().to_owned();
    let meta = |fixture: &Fixture| fixture.label(fixture.item("projects", &key, "card-status"));
    let before = meta(&fixture);

    // The fixture launcher has no editor beside it.
    fixture.click(fixture.element("open-editor"));
    fixture.settle();

    assert!(fixture.shows(fixture.element("opening-pane")));
    assert_eq!(text(&fixture, "opening-heading"), "Couldn't start the editor");
    assert!(fixture.shows(fixture.element("failure-reason")));
    assert!(!text(&fixture, "failure-reason").is_empty());
    assert!(!fixture.shows(fixture.element("failure-at")));
    assert!(!fixture.shows(fixture.element("opening-summary")));
    // No step ran, so there is no bar, step list or time to show.
    assert!(!fixture.shows(fixture.element("opening-segments")));
    assert!(!fixture.shows(fixture.element("startup-steps-box")));
    assert!(!fixture.shows(fixture.element("opening-elapsed")));
    assert_eq!(meta(&fixture), before);
    assert!(!fixture.shows(fixture.element("stop-editor")));
    assert!(!fixture.shows(fixture.element("cancel-opening")));
    assert!(!fixture.shows(fixture.element("retry-blocked")));
    assert!(enabled(&fixture, fixture.element("retry-opening")));
    assert_eq!(fixture.state().status, "");

    fixture.click(fixture.element("dismiss-opening"));

    assert!(fixture.shows(fixture.element("inspector-pane")));
    assert!(!fixture.shows(fixture.element("opening-pane")));
}

#[test]
fn a_long_failure_scrolls_and_keeps_what_can_be_done_in_view() {
    let mut fixture = Fixture::new();
    let project = create(&mut fixture, "demo");
    let editor = editor(&fixture, &project);
    editor.report.record(step(StartupStep::Boot, "Metal"));
    rescan(&mut fixture);
    follow_until(&mut fixture, &project, |progress| progress.snapshot.is_some());
    editor.report.record(StartupEvent::Failed {
        reason: vec!["the asset database could not be opened"; 60].join("\n"),
    });
    follow_until(&mut fixture, &project, |progress| progress.outcome.is_some());
    select(&mut fixture, &project);

    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let rect =
        |id| acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, fixture.element(id)).unwrap();
    let pane = rect("opening-pane");
    let reason = rect("failure-reason");
    assert!(reason.height.get() > pane.height.get(), "{reason:?} {pane:?}");
    for id in ["dismiss-opening", "retry-opening"] {
        let button = rect(id);
        assert!(
            button.y >= pane.y && button.y + button.height.get() <= pane.y + pane.height.get(),
            "{id} {button:?} {pane:?}"
        );
    }
}
