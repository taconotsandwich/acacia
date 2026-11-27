//! What a reading must wait for, and what it must not outlive: the orders a game
//! cannot be asked for on cue, so these read from a scripted link.

use super::*;

#[test]
fn a_reading_no_newer_than_the_one_held_does_not_replace_it() {
    let (mut view, mut link, start) = reading_master();
    let shows = |view: &AnalysisView<u64>| view.text(start).spectrum;

    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(None, Some(spectrum(10, 0.5)))]),
    ));
    view.update(&mut link, start);
    assert!(shows(&view).contains("at -6.0 dB"), "{}", shows(&view));

    // The analyzer's own count runs behind: this reading is from before.
    link.observation = Some(observation(
        3,
        1,
        with_rows(vec![row(None, Some(spectrum(9, 0.25)))]),
    ));
    view.update(&mut link, start);
    assert!(shows(&view).contains("at -6.0 dB"), "{}", shows(&view));

    // The observation is older than what was taken, whatever it holds.
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(None, Some(spectrum(11, 0.25)))]),
    ));
    view.update(&mut link, start);
    assert!(shows(&view).contains("at -6.0 dB"), "{}", shows(&view));

    link.observation = Some(observation(
        4,
        1,
        with_rows(vec![row(None, Some(spectrum(11, 0.25)))]),
    ));
    view.update(&mut link, start);
    assert!(shows(&view).contains("at -12.0 dB"), "{}", shows(&view));
}

#[test]
fn a_reading_waits_for_the_edit_that_started_it() {
    let start = Instant::now();
    let mut link = Scripted {
        status: live(),
        observation: Some(observation(1, 1, inspection())),
        ..Default::default()
    };
    let mut view = AnalysisView::default();
    view.update(&mut link, start);
    view.analyze_bus(&mut link);
    assert_eq!(link.operations(), ["start_spectrum", "start_loudness"]);

    // Someone else's tap, seen before this view's start has been.
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(Some(loudness(5, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.starts_with("Waiting"));

    link.observe_all(4);
    link.observation = Some(observation(
        3,
        1,
        with_rows(vec![row(Some(loudness(6, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.starts_with("Waiting"));

    link.observation = Some(observation(
        4,
        1,
        with_rows(vec![row(Some(loudness(7, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("Momentary -20.0 LUFS"));
}

#[test]
fn a_reading_from_before_a_reset_is_not_shown() {
    let (mut view, mut link, start) = reading_master();
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(Some(loudness(10, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("-20.0"));

    view.reset(&mut link);
    assert_eq!(link.operations().last(), Some(&"reset_loudness"));
    assert!(view.text(start).loudness.starts_with("Waiting"));

    // Published before the edit got there.
    link.observation = Some(observation(
        3,
        1,
        with_rows(vec![row(Some(loudness(11, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.starts_with("Waiting"));

    // The edit has been seen, but it applies at the next render.
    link.observe_all(4);
    link.observation = Some(observation(
        4,
        1,
        with_rows(vec![row(Some(loudness(12, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.starts_with("Waiting"));

    link.observation = Some(observation(
        5,
        1,
        with_rows(vec![row(Some(loudness(13, -40.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("Momentary -40.0 LUFS"));
}

#[test]
fn a_new_runtime_clears_what_was_read_and_starts_again() {
    let (mut view, mut link, start) = reading_master();
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(
            Some(loudness(100, -20.0)),
            Some(spectrum(100, 0.5)),
        )]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("-20.0"));
    assert_eq!(link.sent.len(), 2);

    // A new tap counts from the start, so a low count is not an old reading.
    link.observation = Some(observation(3, 2, inspection()));
    view.update(&mut link, start);
    assert_eq!(
        link.operations(),
        [
            "start_spectrum",
            "start_loudness",
            "start_spectrum",
            "start_loudness"
        ]
    );
    assert!(view.text(start).loudness.starts_with("Waiting"));
    assert!(view.text(start).spectrum.starts_with("Waiting"));

    link.observe_all(4);
    link.observation = Some(observation(
        4,
        2,
        with_rows(vec![row(Some(loudness(1, -30.0)), Some(spectrum(1, 0.25)))]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("-30.0"));
    assert!(view.text(start).spectrum.contains("-12.0 dB"));
}

#[test]
fn stop_of_play_forgets_the_game() {
    let (mut view, mut link, start) = reading_master();
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(Some(loudness(10, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("-20.0"));

    link.status = None;
    link.observation = None;
    view.update(&mut link, start);
    let text = view.text(start);
    assert_eq!(text.status, "Not playing.");
    assert!(text.loudness.is_empty(), "{text:?}");
    assert!(text.buses.is_empty(), "{text:?}");
    // A game that has gone took its taps with it.
    assert_eq!(link.sent.len(), 2);

    // The next game's runtime is no restart of the last.
    link.status = live();
    link.observation = Some(observation(5, 1, inspection()));
    view.update(&mut link, start);
    assert_eq!(link.sent.len(), 2);
    assert!(view.text(start).status.contains("Live."));
}

#[test]
fn a_game_gone_quiet_is_said_to_be_held() {
    let (mut view, mut link, start) = reading_master();
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(Some(loudness(10, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(!view.text(start).status.contains("No new analysis"));

    // The game keeps answering, paused, and its analyzers publish nothing new.
    let later = start + HELD_AFTER + Duration::from_millis(100);
    link.observation = Some(observation(
        3,
        1,
        with_rows(vec![row(Some(loudness(10, -20.0)), None)]),
    ));
    view.update(&mut link, later);
    let text = view.text(later);
    assert!(
        text.status.contains("No new analysis for 1.1 s"),
        "{text:?}"
    );
    assert!(text.loudness.contains("-20.0"), "{text:?}");

    link.status = Some(LiveStatus::Stalled { runtime: 1 });
    view.update(&mut link, later);
    let text = view.text(later);
    assert!(text.status.contains("not answering"), "{text:?}");
    assert!(text.loudness.contains("-20.0"), "{text:?}");
}

#[test]
fn an_analyzer_the_game_no_longer_runs_is_said_to_have_stopped() {
    let (mut view, mut link, start) = reading_master();
    link.observation = Some(observation(
        2,
        1,
        with_rows(vec![row(Some(loudness(100, -20.0)), None)]),
    ));
    view.update(&mut link, start);
    link.observation = Some(observation(3, 1, inspection()));
    view.update(&mut link, start);
    let text = view.text(start);
    assert!(
        text.loudness.contains("not running this loudness"),
        "{text:?}"
    );
    assert!(
        text.spectrum.contains("not running this spectrum"),
        "{text:?}"
    );

    // Started again by someone else, it counts from the start.
    link.observation = Some(observation(
        4,
        1,
        with_rows(vec![row(Some(loudness(1, -30.0)), None)]),
    ));
    view.update(&mut link, start);
    assert!(view.text(start).loudness.contains("-30.0"));
}
