use acacia_editor_protocol::startup::StartupEvent;
use acacia_editor_protocol::startup::snapshot::StartupSnapshot;

use super::*;

fn step(step: StartupStep, detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: detail.into(),
    }
}

fn item(done: u64, total: Option<u64>, label: &str) -> StartupEvent {
    StartupEvent::Item {
        done,
        total,
        label: label.into(),
    }
}

/// A start the launcher began at 0 that reported `events`, each at the time
/// paired with it.
fn reported(cancellable: bool, events: &[(u64, StartupEvent)]) -> OpeningProgress {
    let mut snapshot = StartupSnapshot::new(1, 0);
    for (at_ms, event) in events {
        snapshot.apply(event.clone(), *at_ms);
    }
    OpeningProgress {
        snapshot: Some(snapshot),
        ..OpeningProgress::new(cancellable, 0)
    }
}

/// A start four steps in, importing asset 412 of 5,120.
fn importing(cancellable: bool) -> OpeningProgress {
    reported(
        cancellable,
        &[
            (0, step(StartupStep::Boot, "Metal")),
            (800, step(StartupStep::Packages, "")),
            (900, step(StartupStep::Project, "")),
            (1_300, step(StartupStep::Import, "first import on this machine")),
            (39_000, item(412, Some(5_120), "assets/textures/rock_albedo.png")),
        ],
    )
}

fn history(steps: &[(StartupStep, u64)]) -> Vec<StepDuration> {
    steps.iter().map(|&(step, ms)| StepDuration { step, ms }).collect()
}

fn states(panel: &OpeningPanel) -> Vec<StepState> {
    panel.steps.iter().map(|row| row.state).collect()
}

fn ended(mut progress: OpeningProgress, outcome: OpeningOutcome, exited: bool) -> OpeningProgress {
    progress.outcome = Some(outcome);
    progress.exited = exited;
    progress
}

use StepState::{Done, Failed, Pending, Running};

#[test]
fn a_start_under_way_shows_its_running_step_and_counts_its_items() {
    let panel = opening_panel("shooter-3d", &importing(true), &[], 41_500);

    assert_eq!(panel.heading, "Opening shooter-3d");
    assert_eq!(panel.elapsed_ms, 41_500);
    assert_eq!(clock(panel.elapsed_ms), "0:41");
    assert_eq!(
        states(&panel),
        [Done, Done, Done, Running, Pending, Pending, Pending, Pending, Pending]
    );
    let titles: Vec<_> = panel.steps.iter().map(|row| row.title).collect();
    assert_eq!(titles[0], "Start editor");
    assert_eq!(titles[8], "Show window");
    let times: Vec<_> = panel.steps[..5].iter().map(|row| row.elapsed_ms).collect();
    assert_eq!(times, [Some(800), Some(100), Some(400), Some(40_200), None]);
    // Without a last start every step weighs the same.
    assert!(panel.segments.iter().all(|segment| segment.weight == 1));
    let segment_states: Vec<_> = panel.segments.iter().map(|segment| segment.state).collect();
    assert_eq!(segment_states, states(&panel));
    assert_eq!(panel.summary, "Step 4 of 9");
    assert_eq!(
        panel.current,
        Some(CurrentStep {
            title: "Import assets",
            detail: "first import on this machine".into(),
            count: Some(ItemCount {
                done: 412,
                total: 5_120,
            }),
            item: "assets/textures/rock_albedo.png".into(),
            fraction: Some(412.0 / 5_120.0),
        })
    );
    let overall = (3.0 + 412.0 / 5_120.0) / 9.0;
    assert!((panel.overall - overall).abs() < 1e-6, "{}", panel.overall);
    assert_eq!(panel.row, "Step 4/9 · Import assets 412 / 5,120");
    assert_eq!(panel.updated, "last update 2.5s ago");
    assert_eq!(panel.quiet, None);
    assert_eq!(panel.failure, None);
    assert!(panel.cancellable);
    assert!(!panel.attached);
}

#[test]
fn a_quiet_editor_is_named_and_one_from_an_earlier_launcher_cannot_be_cancelled() {
    let progress = reported(
        false,
        &[
            (0, step(StartupStep::Boot, "Metal")),
            (1_000, step(StartupStep::Extensions, "")),
            (2_000, item(2, None, "Rust editor image")),
        ],
    );

    assert_eq!(opening_panel("p", &progress, &[], 11_999).quiet, None);
    let quiet = opening_panel("p", &progress, &[], 14_000);
    assert_eq!(quiet.quiet.as_deref(), Some("No update from the editor for 0:12"));
    let current = quiet.current.unwrap();
    assert_eq!(current.title, "Load editor extensions");
    assert_eq!(current.item, "Rust editor image");
    // An item without a total, and a step with no earlier time, say nothing
    // about how far the step has got.
    assert_eq!(current.count, None);
    assert_eq!(current.fraction, None);
    assert_eq!(quiet.row, "Step 7/9 · Load editor extensions");
    assert!(!quiet.cancellable);
    assert!(quiet.attached);
}

#[test]
fn the_last_start_weighs_the_segments_and_gives_the_time_left() {
    let last = history(&[
        (StartupStep::Boot, 1_000),
        (StartupStep::Packages, 2_000),
        (StartupStep::Import, 12_000),
    ]);
    let progress = reported(
        true,
        &[
            (0, step(StartupStep::Boot, "Metal")),
            (1_000, step(StartupStep::Packages, "")),
        ],
    );

    let panel = opening_panel("p", &progress, &last, 2_000);
    let weights: Vec<_> = panel.segments.iter().map(|segment| segment.weight).collect();
    // Against the longest step, and never less than a sliver.
    assert_eq!(weights, [1, 2, 1, 12, 1, 1, 1, 1, 1]);
    assert_eq!(panel.summary, "Step 2 of 9 · about 0:13 left from the last open");
    // A step that counts nothing fills by its time against the last start.
    assert_eq!(panel.current.unwrap().fraction, Some(0.5));
    // The time left rounds up, so it never reads 0:00 while steps remain.
    assert_eq!(
        opening_panel("p", &progress, &last, 2_500).summary,
        "Step 2 of 9 · about 0:13 left from the last open"
    );
    assert_eq!(
        opening_panel("p", &progress, &last, 14_900).summary,
        "Step 2 of 9 · about 0:01 left from the last open"
    );

    let late = opening_panel("p", &progress, &last, 20_000);
    assert_eq!(late.summary, "Step 2 of 9 · taking longer than last time (+0:05)");
    assert_eq!(late.current.unwrap().fraction, Some(1.0));
}

#[test]
fn before_the_editor_reports_the_panel_says_it_is_starting() {
    let progress = OpeningProgress::new(true, 0);

    let panel = opening_panel("p", &progress, &[], 1_500);
    assert_eq!(panel.summary, "Step 1 of 9");
    assert_eq!(panel.row, "Step 1/9 · Start editor");
    assert_eq!(panel.steps[0].state, Running);
    assert_eq!(panel.steps[0].elapsed_ms, Some(1_500));
    assert_eq!(panel.updated, "last update 1.5s ago");
}

#[test]
fn a_failed_start_names_its_step_and_keeps_the_editor_it_left_running() {
    let progress = reported(
        true,
        &[
            (0, step(StartupStep::Boot, "Metal")),
            (1_000, step(StartupStep::Packages, "")),
            (2_000, step(StartupStep::Project, "")),
            (
                4_500,
                StartupEvent::Failed {
                    reason: "bad manifest".into(),
                },
            ),
        ],
    );
    let failed = OpeningOutcome::Failed {
        reason: "bad manifest".into(),
    };
    let running = ended(progress.clone(), failed.clone(), false);

    let panel = opening_panel("p", &running, &[], 60_000);
    assert!(shows_opening(&running));
    assert_eq!(panel.heading, "The project did not open");
    assert_eq!(panel.row, "The project did not open");
    assert_eq!(panel.elapsed_ms, 4_500);
    assert_eq!(panel.steps[2].state, Failed);
    assert_eq!(panel.steps[2].elapsed_ms, Some(2_500));
    assert_eq!(panel.steps[3].state, Pending);
    assert_eq!(panel.summary, "");
    assert_eq!(panel.current, None);
    assert_eq!(panel.quiet, None);
    assert!(!panel.cancellable);
    assert!(!panel.attached);
    assert_eq!(
        panel.failure,
        Some(Failure {
            reason: "bad manifest".into(),
            at: Some("Failed at step 3 of 9: Open project".into()),
            log_tail: String::new(),
            stop_editor: true,
            retry_blocked: Some("The editor of this start is still running"),
        })
    );

    let gone = opening_panel("p", &ended(progress, failed, true), &[], 60_000);
    let failure = gone.failure.unwrap();
    assert!(!failure.stop_editor);
    assert_eq!(failure.retry_blocked, None);
}

#[test]
fn an_editor_that_exited_shows_how_and_the_end_of_its_log() {
    let exited = OpeningOutcome::Exited {
        status: Some("signal 9".into()),
        during: Some(StartupStep::Import),
        log_tail: vec!["importing rock.png".into(), "out of memory".into()],
    };
    let progress = ended(importing(true), exited, true);

    let panel = opening_panel("p", &progress, &[], 60_000);
    assert_eq!(panel.heading, "Editor exited (signal 9) during Import assets");
    assert_eq!(
        panel.failure,
        Some(Failure {
            reason: String::new(),
            at: Some("Failed at step 4 of 9: Import assets".into()),
            log_tail: "importing rock.png\nout of memory".into(),
            stop_editor: false,
            retry_blocked: None,
        })
    );

    let silent = OpeningOutcome::Exited {
        status: None,
        during: None,
        log_tail: Vec::new(),
    };
    let before = ended(OpeningProgress::new(false, 0), silent, true);
    let panel = opening_panel("p", &before, &[], 3_000);
    assert_eq!(panel.heading, "Editor exited before it reported");
    assert_eq!(
        panel.failure.unwrap().at.as_deref(),
        Some("Failed at step 1 of 9: Start editor")
    );
}

#[test]
fn an_editor_that_never_started_or_cannot_be_followed_says_why() {
    let not_started = OpeningProgress::not_started("no editor beside the launcher".into(), 0);
    let panel = opening_panel("p", &not_started, &[], 1_000);
    assert_eq!(panel.heading, "Couldn't start the editor");
    assert!(!panel.started);
    assert_eq!(
        panel.failure,
        Some(Failure {
            reason: "no editor beside the launcher".into(),
            at: None,
            log_tail: String::new(),
            stop_editor: false,
            retry_blocked: None,
        })
    );

    let unfollowable = OpeningOutcome::Unfollowable {
        reason: "current.json: expected value".into(),
    };
    let progress = ended(importing(true), unfollowable, false);
    let panel = opening_panel("p", &progress, &[], 60_000);
    assert_eq!(panel.heading, "Can't follow this start");
    assert!(panel.started);
    let failure = panel.failure.unwrap();
    assert_eq!(failure.reason, "current.json: expected value");
    assert!(failure.stop_editor);
    assert!(failure.retry_blocked.is_some());
}

#[test]
fn only_a_start_under_way_or_one_that_went_wrong_is_shown() {
    assert!(shows_opening(&importing(true)));
    assert!(!shows_opening(&ended(importing(true), OpeningOutcome::Ready, false)));
    assert!(!shows_opening(&ended(importing(true), OpeningOutcome::Cancelled, true)));
    assert!(shows_opening(&OpeningProgress::not_started("no editor".into(), 0)));
}

#[test]
fn times_read_as_a_clock_or_in_seconds_and_counts_group_their_thousands() {
    assert_eq!(clock(0), "0:00");
    assert_eq!(clock(999), "0:00");
    assert_eq!(clock(61_000), "1:01");
    assert_eq!(clock(3_725_000), "1:02:05");
    assert_eq!(duration(0), "0.0s");
    assert_eq!(duration(38_250), "38.2s");
    assert_eq!(duration(59_999), "59.9s");
    assert_eq!(duration(61_000), "1:01");
    assert_eq!(grouped(0), "0");
    assert_eq!(grouped(999), "999");
    assert_eq!(grouped(5_120), "5,120");
    assert_eq!(grouped(1_234_567), "1,234,567");
}
