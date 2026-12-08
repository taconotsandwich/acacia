use crate::{PlayInputAction, PlayInputDiff, PlayInputMirror, PlayInputQuery, PlayInputState, PlayInputTracker};

fn action(name: &str, value: &str) -> PlayInputAction {
    PlayInputAction {
        user: 0,
        map: "Gameplay".into(),
        action: name.into(),
        phase: "Performed".into(),
        value: value.into(),
        handlers: Vec::new(),
    }
}

#[test]
fn input_state_diff_carries_only_changed_actions() {
    let mut tracker = PlayInputTracker::default();
    let mut mirror = PlayInputMirror::default();
    let mut state = PlayInputState {
        actions: vec![action("Jump", "true"), action("Move", "[1, 0]")],
        ..Default::default()
    };
    let first = tracker.diff(PlayInputQuery::default(), state.clone());
    assert!(first.reset);
    assert_eq!(first.actions.len(), 2);
    assert!(mirror.apply(first));
    assert_eq!(mirror.state(), &state);
    let query = PlayInputQuery {
        since: mirror.revision(),
        trace: false,
    };
    let unchanged = tracker.diff(query, state.clone());
    assert!(unchanged.is_empty());
    assert!(!mirror.apply(unchanged));
    state.actions[1].value = "[0, 1]".into();
    let changed = tracker.diff(query, state.clone());
    assert_eq!(changed.actions, vec![state.actions[1].clone()]);
    assert!(changed.state.is_none());
    assert!(mirror.apply(changed));
    assert_eq!(mirror.state(), &state);
    state.actions.remove(0);
    let removed = tracker.diff(
        PlayInputQuery {
            since: mirror.revision(),
            trace: false,
        },
        state.clone(),
    );
    assert_eq!(removed.removed.len(), 1);
    assert!(mirror.apply(removed));
    assert_eq!(mirror.state(), &state);
    let reset = tracker.diff(query, state.clone());
    assert!(reset.reset, "a missed revision resynchronizes the mirror");
    assert!(!mirror.apply(reset), "the reconstructed state is unchanged");
}

#[test]
fn input_state_diff_reports_metadata_and_resets_stale_actions() {
    let mut tracker = PlayInputTracker::default();
    let mut mirror = PlayInputMirror::default();
    let state = PlayInputState {
        actions: vec![action("Jump", "true")],
        ..Default::default()
    };
    mirror.apply(tracker.diff(PlayInputQuery::default(), state));
    let next = PlayInputState {
        keyboard_held: vec!["Keyboard/Space".into()],
        ..Default::default()
    };
    let diff = tracker.diff(PlayInputQuery::default(), next.clone());
    assert!(diff.state.is_some());
    mirror.apply(diff);
    assert_eq!(mirror.state(), &next);
}

#[test]
fn input_state_diff_carries_subscription_changes_without_an_action_phase_change() {
    let mut tracker = PlayInputTracker::default();
    let mut mirror = PlayInputMirror::default();
    let mut state = PlayInputState {
        actions: vec![action("Jump", "false")],
        ..Default::default()
    };
    mirror.apply(tracker.diff(PlayInputQuery::default(), state.clone()));
    state.actions[0].handlers.push(crate::PlayInputHandler {
        event: "Started".into(),
        owner: "Player".into(),
        execution_order: -5,
        method: "Player.Jump".into(),
        enabled: true,
    });
    let diff = tracker.diff(
        PlayInputQuery {
            since: mirror.revision(),
            trace: false,
        },
        state.clone(),
    );
    assert_eq!(diff.actions, state.actions);
    assert!(diff.state.is_none());
    assert!(mirror.apply(diff));
    state.actions[0].handlers.clear();
    let diff = tracker.diff(
        PlayInputQuery {
            since: mirror.revision(),
            trace: false,
        },
        state.clone(),
    );
    assert!(mirror.apply(diff));
    assert_eq!(mirror.state(), &state);
}

#[test]
fn trace_pause_keeps_live_actions_current_and_resume_keeps_each_users_cursor() {
    let event = |user, sequence| crate::PlayInputTraceEntry {
        user,
        sequence,
        ..Default::default()
    };
    let mut tracker = PlayInputTracker::default();
    let mut mirror = PlayInputMirror::default();
    let mut state = PlayInputState {
        actions: vec![action("Jump", "true")],
        trace: vec![event(0, 1), event(1, 1)],
        ..Default::default()
    };
    mirror.apply(tracker.diff(
        PlayInputQuery {
            trace: true,
            ..Default::default()
        },
        state.clone(),
    ));
    assert_eq!(mirror.state().trace.len(), 2);
    state.trace.push(event(0, 2));
    state.actions[0].value = "false".into();
    let paused = tracker.diff(
        PlayInputQuery {
            trace: false,
            since: mirror.revision(),
        },
        state.clone(),
    );
    assert!(paused.trace.is_empty());
    mirror.apply(paused);
    assert_eq!(mirror.state().actions[0].value, "false");
    assert_eq!(mirror.state().trace.len(), 2);
    let resumed = tracker.diff(
        PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        },
        state.clone(),
    );
    assert_eq!(resumed.trace, [event(0, 2)]);
    mirror.apply(resumed);
    assert_eq!(mirror.state(), &state);
    let same = tracker.diff(
        PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        },
        state.clone(),
    );
    assert!(same.is_empty());
    let reset = tracker.diff(
        PlayInputQuery {
            trace: false,
            since: 999,
        },
        state.clone(),
    );
    mirror.apply(reset);
    assert_eq!(mirror.state().trace.len(), 3, "paused resync keeps displayed history");
    let resumed = tracker.diff(
        PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        },
        state.clone(),
    );
    assert!(resumed.trace_reset);
    mirror.apply(resumed);
    assert_eq!(mirror.state(), &state, "resync replaces history without duplicates");
}

#[test]
fn trace_display_retains_only_its_newest_bounded_entries() {
    let mut tracker = PlayInputTracker::default();
    let mut mirror = PlayInputMirror::default();
    let mut state = PlayInputState {
        trace: (1..=600)
            .map(|sequence| crate::PlayInputTraceEntry {
                sequence,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    mirror.apply(tracker.diff(
        PlayInputQuery {
            trace: true,
            ..Default::default()
        },
        state.clone(),
    ));
    assert_eq!(mirror.state().trace.len(), 512);
    assert_eq!(mirror.state().trace[0].sequence, 89);
    state.trace.push(crate::PlayInputTraceEntry {
        sequence: 601,
        ..Default::default()
    });
    mirror.apply(tracker.diff(
        PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        },
        state,
    ));
    assert_eq!(mirror.state().trace.len(), 512);
    assert_eq!(mirror.state().trace[0].sequence, 90);
    assert_eq!(mirror.state().trace.last().unwrap().sequence, 601);
}

#[test]
fn a_whole_input_diff_is_the_revision_after_the_one_asked_for() {
    let state = PlayInputState {
        actions: vec![action("Jump", "true")],
        ..Default::default()
    };
    let diff = PlayInputDiff::whole(PlayInputQuery { since: 7, trace: false }, state.clone());
    assert_eq!(diff.revision, 8);
    assert!(diff.reset);
    assert_eq!(diff.actions, state.actions);
}

#[test]
fn reset_diff_still_carries_state_when_tracker_state_is_unchanged() {
    let mut tracker = PlayInputTracker::default();
    let state = PlayInputState {
        keyboard_held: vec!["Keyboard/Space".into()],
        ..Default::default()
    };
    let _initial = tracker.diff(PlayInputQuery::default(), state.clone());

    let reset = tracker.diff(PlayInputQuery::default(), state.clone());
    assert!(reset.reset);
    assert_eq!(reset.state.as_ref(), Some(&state));
}
