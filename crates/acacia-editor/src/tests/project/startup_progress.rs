use std::cell::RefCell;
use std::path::{Path, PathBuf};

use acacia_editor_protocol::startup::{StartupEvent, StartupStep};

use super::*;

fn two_source_project(root: &Path) -> PathBuf {
    let project = root.join("two-sources");
    std::fs::create_dir_all(project.join("assets/ui")).unwrap();
    std::fs::write(
        project.join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    for name in ["first", "second"] {
        std::fs::write(
            project.join(format!("assets/ui/{name}.html")),
            "<!DOCTYPE html><html><body><label>Hello</label></body></html>",
        )
        .unwrap();
    }
    project
}

fn open_reporting(project: &Path) -> Vec<StartupEvent> {
    let events = RefCell::new(Vec::new());
    let mut state = EditorState::default();
    open_project_into_state_with_progress(&mut state, project, None, &|event| events.borrow_mut().push(event)).unwrap();
    events.into_inner()
}

fn steps(events: &[StartupEvent]) -> Vec<(StartupStep, &str)> {
    events
        .iter()
        .filter_map(|event| match event {
            StartupEvent::Step { step, detail } => Some((*step, detail.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_first_open_reports_each_step_and_every_imported_source() {
    let temp = tempfile::tempdir().unwrap();
    let project = two_source_project(temp.path());

    let events = open_reporting(&project);

    assert_eq!(
        steps(&events),
        [
            (StartupStep::Project, ""),
            (StartupStep::Import, "checking for changed assets"),
            (StartupStep::Import, "first import"),
            (StartupStep::World, ""),
        ]
    );
    let first_import = events
        .iter()
        .rposition(|event| {
            matches!(
                event,
                StartupEvent::Step {
                    step: StartupStep::Import,
                    ..
                }
            )
        })
        .unwrap();
    let world = events.len() - 1;
    let items: Vec<(u64, Option<u64>, &str)> = events[first_import + 1..world]
        .iter()
        .map(|event| match event {
            StartupEvent::Item { done, total, label } => (*done, *total, label.as_str()),
            other => panic!("only items come between the import and world steps: {other:?}"),
        })
        .collect();
    assert!(items.windows(2).all(|pair| pair[0].0 <= pair[1].0), "{items:?}");
    assert!(items.iter().all(|(_, total, _)| *total == Some(2)), "{items:?}");
    assert_eq!(items.last().map(|item| item.0), Some(2), "{items:?}");
    let mut labels: Vec<&str> = items.iter().map(|item| item.2).collect();
    labels.sort_unstable();
    labels.dedup();
    assert_eq!(labels, ["assets/ui/first.html", "assets/ui/second.html"]);
}

#[test]
fn an_open_with_nothing_to_import_reports_no_items() {
    let temp = tempfile::tempdir().unwrap();
    let project = two_source_project(temp.path());
    open_reporting(&project);

    let events = open_reporting(&project);

    assert_eq!(
        steps(&events),
        [
            (StartupStep::Project, ""),
            (StartupStep::Import, "checking for changed assets"),
            (StartupStep::World, ""),
        ]
    );
    assert!(
        !events.iter().any(|event| matches!(event, StartupEvent::Item { .. })),
        "{events:?}"
    );
}
