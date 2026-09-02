use super::*;

fn updated(text: &str, selection: Option<(usize, usize)>) -> WindowTextEvent {
    WindowTextEvent::CompositionUpdated {
        text: text.to_owned(),
        selection,
    }
}

fn folded(events: &[WindowTextEvent]) -> WindowTextInput {
    let mut input = WindowTextInput::default();
    for event in events {
        input.ingest(event);
    }
    input
}

#[test]
fn plain_commit_leaves_no_composition() {
    let input = folded(&[WindowTextEvent::Committed("a".to_owned())]);

    assert_eq!(input.committed(), "a");
    assert!(!input.composition().is_active());
    assert_eq!(input.composition().preedit(), "");
}

#[test]
fn commits_accumulate_in_arrival_order_within_a_frame() {
    let input = folded(&[
        WindowTextEvent::Committed("ab".to_owned()),
        WindowTextEvent::Committed("c".to_owned()),
    ]);

    assert_eq!(input.committed(), "abc");
    assert_eq!(input.events().len(), 2);
}

#[test]
fn composition_retains_preedit_and_selection() {
    let input = folded(&[
        WindowTextEvent::CompositionStarted,
        updated("にほ", Some((3, 6))),
    ]);

    assert!(input.composition().is_active());
    assert_eq!(input.composition().preedit(), "にほ");
    assert_eq!(input.composition().selection(), Some((3, 6)));
    assert_eq!(input.committed(), "");
}

#[test]
fn preedit_is_never_committed_text() {
    let input = folded(&[WindowTextEvent::CompositionStarted, updated("にほ", None)]);

    assert_eq!(input.committed(), "");
}

#[test]
fn commit_consumes_the_preedit_but_keeps_the_composition_open() {
    let input = folded(&[
        WindowTextEvent::CompositionStarted,
        updated("にほん", None),
        WindowTextEvent::Committed("日本".to_owned()),
    ]);

    assert_eq!(input.committed(), "日本");
    assert!(input.composition().is_active());
    assert_eq!(input.composition().preedit(), "");
    assert_eq!(input.composition().selection(), None);
}

#[test]
fn composition_ended_drops_the_preedit_uncommitted() {
    let input = folded(&[
        WindowTextEvent::CompositionStarted,
        updated("にほ", Some((0, 3))),
        WindowTextEvent::CompositionEnded,
    ]);

    assert_eq!(input.committed(), "");
    assert!(!input.composition().is_active());
    assert_eq!(input.composition().preedit(), "");
    assert_eq!(input.composition().selection(), None);
}

#[test]
fn begin_frame_drops_committed_text_and_events() {
    let mut input = folded(&[WindowTextEvent::Committed("a".to_owned())]);
    input.begin_frame();

    assert_eq!(input.committed(), "");
    assert!(input.events().is_empty());
}

#[test]
fn composition_survives_the_frame_boundary() {
    let mut input = folded(&[WindowTextEvent::CompositionStarted, updated("に", None)]);
    input.begin_frame();

    assert!(input.composition().is_active());
    assert_eq!(input.composition().preedit(), "に");
    assert!(input.events().is_empty());
}

#[test]
fn losing_focus_ends_an_open_composition_once() {
    let mut input = folded(&[WindowTextEvent::CompositionStarted, updated("に", None)]);
    input.lose_focus();

    assert!(!input.composition().is_active());
    assert_eq!(input.composition().preedit(), "");
    assert_eq!(
        input.events(),
        [
            WindowTextEvent::CompositionStarted,
            updated("に", None),
            WindowTextEvent::CompositionEnded,
        ]
    );
}

#[test]
fn losing_focus_without_a_composition_reports_nothing() {
    let mut input = folded(&[WindowTextEvent::Committed("a".to_owned())]);
    input.lose_focus();

    assert_eq!(input.events(), [WindowTextEvent::Committed("a".to_owned())]);
}

#[test]
fn losing_focus_keeps_text_committed_earlier_in_the_frame() {
    let mut input = folded(&[
        WindowTextEvent::Committed("a".to_owned()),
        WindowTextEvent::CompositionStarted,
        updated("に", None),
    ]);
    input.lose_focus();

    assert_eq!(input.committed(), "a");
}

#[test]
fn a_second_focus_loss_reports_no_further_end() {
    let mut input = folded(&[WindowTextEvent::CompositionStarted]);
    input.lose_focus();
    input.lose_focus();

    assert_eq!(
        input.events(),
        [
            WindowTextEvent::CompositionStarted,
            WindowTextEvent::CompositionEnded,
        ]
    );
}
