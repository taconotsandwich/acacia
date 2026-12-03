use super::*;

fn step(step: StartupStep, detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: detail.into(),
    }
}

fn item(done: u64) -> StartupEvent {
    StartupEvent::Item {
        done,
        total: Some(10),
        label: format!("assets/{done}.png"),
    }
}

fn record(step: StartupStep, detail: &str, started_ms: u64, ended_ms: Option<u64>) -> StepRecord {
    StepRecord {
        step,
        detail: detail.into(),
        started_ms,
        ended_ms,
    }
}

#[test]
fn a_step_ends_the_one_before_it_and_a_step_reported_again_takes_its_detail() {
    let mut snapshot = StartupSnapshot::new(7, 0);
    assert!(snapshot.apply(step(StartupStep::Boot, "Metal"), 10));
    assert!(snapshot.apply(step(StartupStep::Import, ""), 30));
    assert!(snapshot.apply(item(1), 40));
    assert!(snapshot.apply(step(StartupStep::Import, "first import"), 50));

    assert_eq!(
        snapshot.steps,
        [
            record(StartupStep::Boot, "Metal", 10, Some(30)),
            record(StartupStep::Import, "first import", 30, None),
        ]
    );
    // The step is still the same one, so its item stands.
    assert_eq!(snapshot.item.as_ref().map(|item| item.done), Some(1));
    assert_eq!(snapshot.running().map(|step| step.step), Some(StartupStep::Import));
    assert_eq!(snapshot.updated_ms, 50);
    assert_eq!(snapshot.pid, 7);
}

#[test]
fn an_item_replaces_the_last_one_until_the_next_step() {
    let mut snapshot = StartupSnapshot::new(1, 0);
    snapshot.apply(step(StartupStep::Import, ""), 0);
    snapshot.apply(item(1), 1);
    snapshot.apply(
        StartupEvent::Item {
            done: 2,
            total: None,
            label: "Rust editor image".into(),
        },
        2,
    );
    assert_eq!(
        snapshot.item,
        Some(StartupItem {
            done: 2,
            total: None,
            label: "Rust editor image".into(),
        })
    );
    snapshot.apply(step(StartupStep::World, ""), 3);
    assert_eq!(snapshot.item, None);
}

#[test]
fn the_first_verdict_ends_the_running_step_and_nothing_changes_after_it() {
    let mut snapshot = StartupSnapshot::new(1, 0);
    snapshot.apply(step(StartupStep::Project, ""), 100);
    snapshot.apply(item(3), 150);
    let failed = StartupEvent::Failed {
        reason: "missing world".into(),
    };
    assert!(snapshot.apply(failed, 400));
    let after = snapshot.clone();

    assert_eq!(
        snapshot.verdict,
        Some(StartupVerdict::Failed {
            at_ms: 400,
            reason: "missing world".into(),
        })
    );
    assert_eq!(snapshot.steps[0].ended_ms, Some(400));
    assert_eq!(snapshot.item, None);
    assert_eq!(snapshot.running(), None);
    // Recovery opens a window after the failure: that is not a second
    // verdict.
    assert!(!snapshot.apply(step(StartupStep::Window, ""), 500));
    assert!(!snapshot.apply(StartupEvent::Ready, 600));
    assert_eq!(snapshot, after);

    let mut ready = StartupSnapshot::new(1, 0);
    ready.apply(step(StartupStep::Window, ""), 10);
    ready.apply(StartupEvent::Ready, 25);
    assert_eq!(ready.verdict, Some(StartupVerdict::Ready { at_ms: 25 }));
    assert_eq!(ready.verdict.as_ref().map(StartupVerdict::at_ms), Some(25));
    assert_eq!(ready.steps[0].ended_ms, Some(25));
}

#[test]
fn ending_stops_only_the_running_step() {
    let mut snapshot = StartupSnapshot::new(1, 0);
    snapshot.end(5);
    assert!(snapshot.steps.is_empty());

    snapshot.apply(step(StartupStep::Boot, ""), 10);
    snapshot.apply(step(StartupStep::Packages, ""), 20);
    snapshot.end(45);
    snapshot.end(90);
    assert_eq!(snapshot.steps[0].ended_ms, Some(20));
    assert_eq!(snapshot.steps[1].ended_ms, Some(45));
    assert_eq!(snapshot.verdict, None);
}

#[test]
fn durations_cover_the_steps_that_ended() {
    let mut snapshot = StartupSnapshot::new(1, 0);
    snapshot.apply(step(StartupStep::Boot, ""), 1_000);
    snapshot.apply(step(StartupStep::Packages, ""), 1_400);
    snapshot.apply(step(StartupStep::Project, ""), 3_400);
    assert_eq!(
        snapshot.durations(),
        [
            StepDuration {
                step: StartupStep::Boot,
                ms: 400,
            },
            StepDuration {
                step: StartupStep::Packages,
                ms: 2_000,
            },
        ]
    );
}

#[test]
fn a_snapshot_round_trips_through_json() {
    let mut snapshot = StartupSnapshot::new(42, 0);
    snapshot.apply(step(StartupStep::Import, "first import\non this machine"), 1);
    snapshot.apply(
        StartupEvent::Item {
            done: 412,
            total: Some(5120),
            label: "assets/textures/rock_albedo.png".into(),
        },
        2,
    );
    let text = serde_json::to_string(&snapshot).unwrap();
    assert_eq!(serde_json::from_str::<StartupSnapshot>(&text).unwrap(), snapshot);

    snapshot.apply(
        StartupEvent::Failed {
            reason: "bad project".into(),
        },
        3,
    );
    let text = serde_json::to_string(&snapshot).unwrap();
    assert!(
        text.contains(r#""verdict":{"kind":"failed","at_ms":3,"reason":"bad project"}"#),
        "{text}"
    );
    assert_eq!(serde_json::from_str::<StartupSnapshot>(&text).unwrap(), snapshot);
}
