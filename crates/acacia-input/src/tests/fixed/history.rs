use super::*;

fn record(
    action: u64,
    value: ActionValue,
    is_delta: bool,
    presses: u32,
    releases: u32,
) -> FixedActionRecord {
    FixedActionRecord {
        action: ActionId(action),
        pressed: value.as_bool(),
        active: true,
        value,
        is_delta,
        press_count: presses,
        release_count: releases,
    }
}

fn frame(frame: u64, actions: Vec<FixedActionRecord>) -> FixedFrameRecord {
    FixedFrameRecord { frame, actions }
}

#[test]
fn subframe_press_and_release_are_seen_once_across_two_samples() {
    let history = VecDeque::from([frame(
        1,
        vec![record(1, ActionValue::Bool(false), false, 1, 1)],
    )]);
    let mut cursor = FrameCursor::default();
    let first = sample(&history, &mut cursor, 9, &[ActionId(1)]);
    assert_eq!(first.tick, 9);
    assert!(!first.overrun);
    assert_eq!(
        first.actions[0].button,
        FixedButtonState {
            is_pressed: false,
            was_pressed: true,
            was_released: true,
            press_count: 1,
        }
    );

    let second = sample(&history, &mut cursor, 10, &[ActionId(1)]);
    assert_eq!(second.tick, 10);
    assert_eq!(second.actions[0].value, ActionValue::Bool(false));
    assert_eq!(second.actions[0].button, FixedButtonState::default());
    assert_eq!(cursor.last_frame, 1);
}

#[test]
fn delta_values_sum_only_unread_frames_then_return_a_typed_zero() {
    let cases = [
        (
            ActionValue::Axis(1.25),
            ActionValue::Axis(-0.25),
            ActionValue::Axis(1.0),
            ActionValue::Axis(0.0),
        ),
        (
            ActionValue::Vector2([1.0, 2.0]),
            ActionValue::Vector2([3.0, -1.0]),
            ActionValue::Vector2([4.0, 1.0]),
            ActionValue::Vector2([0.0; 2]),
        ),
        (
            ActionValue::Vector3([1.0, 2.0, 3.0]),
            ActionValue::Vector3([-1.0, 0.5, 2.0]),
            ActionValue::Vector3([0.0, 2.5, 5.0]),
            ActionValue::Vector3([0.0; 3]),
        ),
    ];
    for (first, second, sum, zero) in cases {
        let history = VecDeque::from([
            frame(1, vec![record(1, first, true, 1, 0)]),
            frame(2, vec![record(1, second, true, 0, 0)]),
        ]);
        let mut cursor = FrameCursor::default();
        let sampled = sample(&history, &mut cursor, 42, &[ActionId(1)]);
        assert_eq!(sampled.actions[0].value, sum);
        assert!(sampled.actions[0].button.is_pressed);
        let empty = sample(&history, &mut cursor, 43, &[ActionId(1)]);
        assert_eq!(empty.actions[0].value, zero);
        assert_eq!(empty.actions[0].button, FixedButtonState::default());
    }
}

#[test]
fn latest_absolute_value_and_held_state_survive_an_empty_span() {
    let history = VecDeque::from([
        frame(1, vec![record(1, ActionValue::Axis(0.25), false, 1, 0)]),
        frame(2, vec![record(1, ActionValue::Axis(0.75), false, 0, 0)]),
    ]);
    let mut cursor = FrameCursor::default();
    let first = sample(&history, &mut cursor, 101, &[ActionId(1)]);
    assert_eq!(first.actions[0].value, ActionValue::Axis(0.75));
    assert_eq!(first.actions[0].button.press_count, 1);
    let second = sample(&history, &mut cursor, 102, &[ActionId(1)]);
    assert_eq!(second.actions[0].value, ActionValue::Axis(0.75));
    assert_eq!(
        second.actions[0].button,
        FixedButtonState {
            is_pressed: true,
            ..FixedButtonState::default()
        }
    );
}

#[test]
fn blocked_record_is_neutral_and_reports_the_release_once() {
    let mut history = VecDeque::from([frame(
        1,
        vec![record(1, ActionValue::Bool(true), false, 1, 0)],
    )]);
    let mut cursor = FrameCursor::default();
    sample(&history, &mut cursor, 1, &[ActionId(1)]);
    let mut blocked_record = record(1, ActionValue::Bool(false), false, 0, 1);
    blocked_record.active = false;
    history.push_back(frame(2, vec![blocked_record]));
    let blocked = sample(&history, &mut cursor, 2, &[ActionId(1)]);
    assert_eq!(blocked.actions[0].value, ActionValue::Bool(false));
    assert_eq!(
        blocked.actions[0].button,
        FixedButtonState {
            was_released: true,
            ..FixedButtonState::default()
        }
    );
    assert_eq!(
        sample(&history, &mut cursor, 3, &[ActionId(1)]).actions[0].button,
        FixedButtonState::default()
    );
}

#[test]
fn a_block_discards_earlier_deltas_and_presses_but_keeps_the_release() {
    let mut delta_block = record(1, ActionValue::Axis(0.0), true, 0, 1);
    delta_block.active = false;
    let mut button_block = record(2, ActionValue::Bool(false), false, 0, 1);
    button_block.active = false;
    let mut history = VecDeque::from([
        frame(
            1,
            vec![
                record(1, ActionValue::Axis(2.0), true, 1, 0),
                record(2, ActionValue::Bool(true), false, 1, 0),
            ],
        ),
        frame(2, vec![delta_block, button_block]),
    ]);
    let blocked = sample(
        &history,
        &mut FrameCursor::default(),
        1,
        &[ActionId(1), ActionId(2)],
    );
    assert_eq!(blocked.actions[0].value, ActionValue::Axis(0.0));
    assert_eq!(blocked.actions[1].value, ActionValue::Bool(false));
    for action in &blocked.actions {
        assert_eq!(
            action.button,
            FixedButtonState {
                was_released: true,
                ..FixedButtonState::default()
            }
        );
    }

    history.push_back(frame(
        3,
        vec![
            record(1, ActionValue::Axis(3.0), true, 1, 0),
            record(2, ActionValue::Bool(true), false, 1, 0),
        ],
    ));
    let active = sample(
        &history,
        &mut FrameCursor::default(),
        2,
        &[ActionId(1), ActionId(2)],
    );
    assert_eq!(active.actions[0].value, ActionValue::Axis(3.0));
    for action in &active.actions {
        assert!(action.button.is_pressed);
        assert_eq!(action.button.press_count, 1);
    }
}

#[test]
fn history_overrun_is_explicit_and_resynchronizes_the_reader() {
    let history = VecDeque::from([
        frame(3, vec![record(1, ActionValue::Bool(true), false, 2, 1)]),
        frame(4, vec![record(1, ActionValue::Bool(true), false, 1, 0)]),
    ]);
    let mut cursor = FrameCursor::default();
    let overrun = sample(&history, &mut cursor, 80, &[ActionId(1)]);
    assert!(overrun.overrun);
    assert_eq!(overrun.actions[0].button.press_count, 3);
    assert!(overrun.actions[0].button.was_released);
    assert_eq!(cursor.last_frame, 4);
    let next = sample(&history, &mut cursor, 81, &[ActionId(1)]);
    assert!(!next.overrun);
    assert_eq!(next.actions[0].button.press_count, 0);
    assert!(!next.actions[0].button.was_released);
}

#[test]
fn latest_source_kind_selects_absolute_or_delta_without_summing_absolute_values() {
    let mut history = VecDeque::from([
        frame(1, vec![record(1, ActionValue::Axis(2.0), true, 1, 0)]),
        frame(2, vec![record(1, ActionValue::Axis(100.0), false, 0, 0)]),
        frame(3, vec![record(1, ActionValue::Axis(3.0), true, 0, 0)]),
    ]);
    let delta = sample(&history, &mut FrameCursor::default(), 1, &[ActionId(1)]);
    assert_eq!(delta.actions[0].value, ActionValue::Axis(5.0));
    history.push_back(frame(
        4,
        vec![record(1, ActionValue::Axis(0.75), false, 0, 0)],
    ));
    let absolute = sample(&history, &mut FrameCursor::default(), 1, &[ActionId(1)]);
    assert_eq!(absolute.actions[0].value, ActionValue::Axis(0.75));
}

#[test]
fn selection_keeps_the_supplied_action_order_and_omits_other_maps() {
    let history = VecDeque::from([frame(
        1,
        vec![
            record(1, ActionValue::Bool(true), false, 1, 0),
            record(2, ActionValue::Axis(0.5), false, 0, 0),
            record(4, ActionValue::Axis(9.0), false, 0, 0),
        ],
    )]);
    let mut cursor = FrameCursor::default();
    let selected = sample(
        &history,
        &mut cursor,
        25,
        &[ActionId(2), ActionId(1), ActionId(3)],
    );
    assert_eq!(
        selected
            .actions
            .iter()
            .map(|sample| sample.action)
            .collect::<Vec<_>>(),
        vec![ActionId(2), ActionId(1), ActionId(3)]
    );
    assert_eq!(selected.actions[2].value, ActionValue::None);
    assert_eq!(selected.actions[2].button, FixedButtonState::default());
}

#[test]
fn an_untyped_neutral_record_does_not_erase_unread_typed_delta() {
    let history = VecDeque::from([
        frame(
            1,
            vec![record(1, ActionValue::Vector2([3.0, 2.0]), true, 1, 0)],
        ),
        frame(2, vec![record(1, ActionValue::None, true, 0, 1)]),
    ]);
    let mut cursor = FrameCursor::default();
    assert_eq!(
        sample(&history, &mut cursor, 1, &[ActionId(1)]).actions[0].value,
        ActionValue::Vector2([3.0, 2.0])
    );
    assert_eq!(
        sample(&history, &mut cursor, 2, &[ActionId(1)]).actions[0].value,
        ActionValue::Vector2([0.0; 2])
    );
}
