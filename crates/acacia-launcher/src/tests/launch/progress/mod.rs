use acacia_editor_protocol::startup::StartupEvent;

use super::*;

fn step(step: StartupStep, detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: detail.into(),
    }
}

/// A start that reported `events`, each at the time paired with it.
fn reported(spawned_ms: u64, events: &[(u64, StartupEvent)]) -> OpeningProgress {
    let mut snapshot = StartupSnapshot::new(1, spawned_ms);
    for (at_ms, event) in events {
        snapshot.apply(event.clone(), *at_ms);
    }
    OpeningProgress {
        snapshot: Some(snapshot),
        ..OpeningProgress::new(true, spawned_ms)
    }
}

fn states(progress: &OpeningProgress) -> Vec<StepState> {
    progress.steps().iter().map(|step| step.state).collect()
}

fn history(steps: &[(StartupStep, u64)]) -> Vec<StepDuration> {
    steps.iter().map(|&(step, ms)| StepDuration { step, ms }).collect()
}

fn close(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1e-6
}

use StepState::{Cancelled, Done, Failed, Pending, Running};

#[test]
fn before_the_editor_reports_the_boot_step_runs_from_the_spawn() {
    let progress = OpeningProgress::new(true, 1_000);

    let steps = progress.steps();
    let names: Vec<_> = steps.iter().map(|step| step.step).collect();
    assert_eq!(names, StartupStep::ALL);
    assert_eq!(
        states(&progress),
        [
            Running, Pending, Pending, Pending, Pending, Pending, Pending, Pending, Pending
        ]
    );
    assert_eq!(steps[0].started_ms, Some(1_000));
    assert_eq!(progress.running().map(|step| step.step), Some(StartupStep::Boot));
    assert_eq!(progress.item(), None);
    assert_eq!(progress.updated_ms(), 1_000);
    assert_eq!(progress.elapsed_ms(1_500), 500);
}

#[test]
fn a_start_that_never_ran_has_no_step_under_way() {
    let progress = OpeningProgress::not_started("no editor".into(), 1_000);

    assert!(states(&progress).iter().all(|state| *state == Pending));
    assert_eq!(progress.running(), None);
    assert!(progress.exited);
    assert!(!progress.cancellable);
    assert_eq!(
        progress.outcome,
        Some(OpeningOutcome::NotStarted {
            reason: "no editor".into()
        })
    );
}

#[test]
fn steps_follow_the_snapshot_and_the_ones_it_went_past_are_done() {
    let progress = reported(
        0,
        &[
            (10, step(StartupStep::Boot, "Metal")),
            (30, step(StartupStep::Import, "first import")),
        ],
    );

    let steps = progress.steps();
    assert_eq!(
        states(&progress),
        [Done, Done, Done, Running, Pending, Pending, Pending, Pending, Pending]
    );
    assert_eq!(steps[0].detail, "Metal");
    assert_eq!((steps[0].started_ms, steps[0].ended_ms), (Some(10), Some(30)));
    // A step the editor went past without reporting has no times.
    assert_eq!((steps[1].started_ms, steps[1].ended_ms), (None, None));
    assert_eq!(steps[3].detail, "first import");
    assert_eq!((steps[3].started_ms, steps[3].ended_ms), (Some(30), None));
    assert_eq!(progress.running().map(|step| step.step), Some(StartupStep::Import));
    assert_eq!(progress.updated_ms(), 30);
}

#[test]
fn an_opened_project_has_every_step_done() {
    let ready = reported(0, &[(10, step(StartupStep::World, "")), (20, StartupEvent::Ready)]);
    assert!(states(&ready).iter().all(|state| *state == Done));
    assert_eq!(ready.running(), None);

    // An editor found open with no snapshot to show for it.
    let attached = OpeningProgress {
        outcome: Some(OpeningOutcome::Ready),
        ..OpeningProgress::new(false, 0)
    };
    assert!(states(&attached).iter().all(|state| *state == Done));
}

#[test]
fn the_step_a_start_ended_on_takes_how_it_ended() {
    let failed = reported(
        0,
        &[
            (10, step(StartupStep::Project, "")),
            (
                20,
                StartupEvent::Failed {
                    reason: "missing world".into(),
                },
            ),
        ],
    );
    assert_eq!(&states(&failed)[..4], [Done, Done, Failed, Pending]);

    for (outcome, state) in [
        (OpeningOutcome::Cancelled, Cancelled),
        (
            OpeningOutcome::Exited {
                status: Some("signal 9".into()),
                during: Some(StartupStep::Project),
                log_tail: Vec::new(),
            },
            Failed,
        ),
        (
            OpeningOutcome::Unfollowable {
                reason: "unreadable".into(),
            },
            Failed,
        ),
    ] {
        let mut progress = reported(0, &[(10, step(StartupStep::Project, ""))]);
        progress.outcome = Some(outcome.clone());
        assert_eq!(&states(&progress)[..4], [Done, Done, state, Pending], "{outcome:?}");
        assert_eq!(progress.running(), None, "{outcome:?}");
    }

    // An editor that exited before its first snapshot ended on its boot.
    let exited = OpeningProgress {
        outcome: Some(OpeningOutcome::Exited {
            status: Some("code 1".into()),
            during: None,
            log_tail: Vec::new(),
        }),
        ..OpeningProgress::new(true, 0)
    };
    assert_eq!(&states(&exited)[..2], [Failed, Pending]);
}

#[test]
fn the_item_shows_only_while_the_start_is_under_way() {
    let mut progress = reported(
        0,
        &[
            (10, step(StartupStep::Import, "")),
            (
                20,
                StartupEvent::Item {
                    done: 412,
                    total: Some(5_120),
                    label: "assets/rock.png".into(),
                },
            ),
        ],
    );
    assert_eq!(progress.item().map(|item| item.done), Some(412));

    progress.outcome = Some(OpeningOutcome::Cancelled);
    assert_eq!(progress.item(), None);
}

#[test]
fn the_time_a_start_took_runs_from_its_first_sign_to_its_end() {
    // The launcher started the editor before its first step.
    let under_way = reported(100, &[(400, step(StartupStep::Boot, ""))]);
    assert_eq!(under_way.elapsed_ms(1_100), 1_000);

    // The editor's clock may run ahead of the launcher's.
    let early = reported(500, &[(300, step(StartupStep::Boot, ""))]);
    assert_eq!(early.elapsed_ms(1_300), 1_000);

    let ready = reported(100, &[(400, step(StartupStep::Boot, "")), (2_100, StartupEvent::Ready)]);
    assert_eq!(ready.elapsed_ms(9_000), 2_000);

    // A start that ended without a verdict stops where its last step did.
    let mut cancelled = reported(100, &[(400, step(StartupStep::Boot, ""))]);
    cancelled.snapshot.as_mut().unwrap().end(1_600);
    cancelled.outcome = Some(OpeningOutcome::Cancelled);
    assert_eq!(cancelled.elapsed_ms(9_000), 1_500);
}

#[test]
fn the_time_left_compares_with_the_last_start_and_says_when_it_runs_over() {
    let progress = reported(0, &[(0, step(StartupStep::Boot, ""))]);
    let last = history(&[(StartupStep::Boot, 4_000), (StartupStep::Import, 6_000)]);

    assert_eq!(
        remaining(&progress, &last, 4_000),
        Some(Remaining::Left(Duration::from_secs(6)))
    );
    assert_eq!(
        remaining(&progress, &last, 10_000),
        Some(Remaining::Left(Duration::ZERO))
    );
    assert_eq!(
        remaining(&progress, &last, 12_000),
        Some(Remaining::Over(Duration::from_secs(2)))
    );
    assert_eq!(remaining(&progress, &[], 4_000), None);
    assert_eq!(remaining(&progress, &history(&[(StartupStep::Boot, 0)]), 4_000), None);
}

#[test]
fn without_a_last_start_every_step_weighs_the_same() {
    let progress = reported(
        0,
        &[(0, step(StartupStep::Boot, "")), (10, step(StartupStep::Project, ""))],
    );
    assert!(close(progress_fraction(&progress, &[], 5_000), 2.0 / 9.0));

    let counting = reported(
        0,
        &[
            (0, step(StartupStep::Import, "")),
            (
                10,
                StartupEvent::Item {
                    done: 1,
                    total: Some(4),
                    label: String::new(),
                },
            ),
        ],
    );
    assert!(close(progress_fraction(&counting, &[], 5_000), 3.25 / 9.0));
}

#[test]
fn a_last_start_weighs_each_step_by_its_time_and_the_running_one_fills_by_time() {
    let last = history(&[
        (StartupStep::Boot, 1_000),
        (StartupStep::Packages, 1_000),
        (StartupStep::Project, 2_000),
    ]);
    let progress = reported(
        0,
        &[
            (0, step(StartupStep::Boot, "")),
            (1_000, step(StartupStep::Packages, "")),
        ],
    );

    assert!(close(progress_fraction(&progress, &last, 1_500), 0.375));
    // A step taking longer than last time waits at its end.
    assert!(close(progress_fraction(&progress, &last, 9_000), 0.5));
}

#[test]
fn an_opened_project_is_all_the_way_and_a_failed_one_keeps_what_it_did() {
    let ready = reported(0, &[(0, step(StartupStep::Window, "")), (10, StartupEvent::Ready)]);
    assert!(close(progress_fraction(&ready, &[], 10), 1.0));

    let failed = reported(
        0,
        &[
            (0, step(StartupStep::Packages, "")),
            (10, StartupEvent::Failed { reason: "bad".into() }),
        ],
    );
    assert!(close(progress_fraction(&failed, &[], 10), 1.0 / 9.0));
}
