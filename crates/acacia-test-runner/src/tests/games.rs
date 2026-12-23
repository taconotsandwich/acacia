use super::*;
use crate::tests::fake_games::{FakeGames, Journal, Step};

/// Longer than anything here may take.
const RUN_LIMIT: Duration = Duration::from_secs(60);

fn messages(log: &CaseLog<'_>) -> Vec<String> {
    log.lines.iter().map(|line| line.message.clone()).collect()
}

/// Games that do `steps`, for a test that has its launch values.
fn started(steps: &[Step], log: &mut CaseLog<'_>) -> CaseGames {
    let steps = [&[Step::Publish], steps].concat();
    let start = FakeGames::starting(&Journal::new(), &steps);
    let mut games = CaseGames::default();
    let phase = Phase::begin("starting the games", RUN_LIMIT);
    let environment = games.start(&start, &phase, &AtomicBool::new(false), log).unwrap();
    assert_eq!(environment.unwrap()["ACACIA_NET_CONNECT"], "quic://127.0.0.1:7777");
    games
}

#[test]
fn launch_values_that_never_come_are_waited_for_until_the_phase_ends_or_the_run_is_canceled() {
    let steps = [Step::Print("client", "waits for a value".into())];
    for (limit, canceled, kind, message) in [
        (
            Duration::from_millis(150),
            false,
            FailureKind::Timeout,
            "starting the games took longer than 150ms: a launch value of the test was not published",
        ),
        (
            RUN_LIMIT,
            true,
            FailureKind::Canceled,
            "a launch value of the test was not published",
        ),
    ] {
        let mut event = |_| {};
        let mut log = CaseLog::new("case", &mut event);
        let journal = Journal::new();
        let mut games = CaseGames::default();
        let began = Instant::now();
        let failure = games
            .start(
                &FakeGames::starting(&journal, &steps),
                &Phase::begin("starting the games", limit),
                &AtomicBool::new(canceled),
                &mut log,
            )
            .unwrap_err();
        assert_eq!((failure.kind, failure.message.as_str()), (kind, message));
        assert!(canceled || began.elapsed() >= limit);
        assert!(began.elapsed() < RUN_LIMIT);
        assert!(!games.failed());
        assert!(games.stop(0, &mut log).is_none());
        assert_eq!(messages(&log), ["[client] waits for a value"]);
        assert_eq!(journal.lines(), ["games started", "games stopped"]);
    }
}

#[test]
fn games_that_cannot_be_started_fail_the_start_with_their_reason() {
    let start: StartGames = Box::new(|| Err(TestFailure::new(FailureKind::Setup, "no thread")));
    let mut event = |_| {};
    let mut log = CaseLog::new("case", &mut event);
    let mut games = CaseGames::default();
    let phase = Phase::begin("starting the games", RUN_LIMIT);
    let failure = games
        .start(&start, &phase, &AtomicBool::new(false), &mut log)
        .unwrap_err();
    assert_eq!(
        (failure.kind, failure.message.as_str()),
        (FailureKind::Setup, "no thread")
    );
    assert!(games.stop(0, &mut log).is_none());
}

#[test]
fn a_game_that_prints_without_end_does_not_hold_a_frame_up_and_loses_no_line() {
    let steps: Vec<Step> = (0..EVENTS_PER_FRAME + 10)
        .map(|line| Step::Print("server", line.to_string()))
        .collect();
    let mut told = Vec::new();
    let mut event = |event| told.push(event);
    let mut log = CaseLog::new("case", &mut event);
    let mut games = started(&steps, &mut log);
    games.take_events(7, &mut log);
    assert_eq!(log.lines.len(), EVENTS_PER_FRAME);
    games.take_events(8, &mut log);
    assert_eq!(log.lines.len(), EVENTS_PER_FRAME + 10);
    let last = log.lines.last().unwrap();
    assert_eq!((last.frame, last.level.as_str()), (8, "info"));
    assert_eq!(last.message, format!("[server] {}", EVENTS_PER_FRAME + 9));
    assert_eq!(log.lines[0].frame, 7);
    drop(log);
    assert_eq!(told.len(), EVENTS_PER_FRAME + 10);
}

#[test]
fn games_that_do_not_settle_are_waited_for_only_so_long_and_their_later_end_is_no_failure() {
    let mut event = |_| {};
    let mut log = CaseLog::new("case", &mut event);
    let mut games = started(&[Step::Hang], &mut log);
    let began = Instant::now();
    games.end_test(3, &mut log);
    assert!(began.elapsed() >= SETTLE_TIMEOUT);
    assert!(began.elapsed() < RUN_LIMIT);
    let again = Instant::now();
    games.end_test(3, &mut log);
    assert!(again.elapsed() < SETTLE_TIMEOUT);

    let steps = [Step::AwaitStop, Step::End(None, "a game ended")];
    let mut games = started(&steps, &mut log);
    games.end_test(3, &mut log);
    assert!(games.stop(3, &mut log).is_none());
}

#[test]
fn a_case_without_a_plan_has_no_games_to_wait_for() {
    let mut event = |_| {};
    let mut log = CaseLog::new("case", &mut event);
    let mut games = CaseGames::default();
    let began = Instant::now();
    games.take_events(0, &mut log);
    games.end_test(0, &mut log);
    assert!(!games.failed());
    assert!(games.stop(0, &mut log).is_none());
    assert!(began.elapsed() < SETTLE_TIMEOUT);
    assert!(log.lines.is_empty());
}
