use crate::{PlayInputAction, PlayInputMirror, PlayInputQuery, PlayInputState, PlayInputTracker};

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
        },
        state.clone(),
    );
    assert!(mirror.apply(diff));
    assert_eq!(mirror.state(), &state);
}
