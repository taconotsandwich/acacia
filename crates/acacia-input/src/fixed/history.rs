use std::collections::VecDeque;

use crate::mapping::neutral_value;
use crate::{ActionId, ActionValue};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FixedActionRecord {
    pub(crate) action: ActionId,
    pub(crate) value: ActionValue,
    pub(crate) pressed: bool,
    pub(crate) active: bool,
    pub(crate) is_delta: bool,
    pub(crate) press_count: u32,
    pub(crate) release_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FixedFrameRecord {
    pub(crate) frame: u64,
    pub(crate) actions: Vec<FixedActionRecord>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FrameCursor {
    pub(crate) last_frame: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FixedButtonState {
    pub is_pressed: bool,
    pub was_pressed: bool,
    pub was_released: bool,
    pub press_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FixedActionSample {
    pub action: ActionId,
    pub value: ActionValue,
    pub button: FixedButtonState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FixedFrameSample {
    pub tick: u32,
    pub actions: Vec<FixedActionSample>,
    pub overrun: bool,
}

pub(crate) fn sample(
    history: &VecDeque<FixedFrameRecord>,
    cursor: &mut FrameCursor,
    tick: u32,
    selected: &[ActionId],
) -> FixedFrameSample {
    let overrun = history
        .front()
        .is_some_and(|first| first.frame > cursor.last_frame.saturating_add(1));
    let actions = selected
        .iter()
        .map(|action| sample_action(history, cursor.last_frame, *action))
        .collect();
    if let Some(latest) = history.back() {
        cursor.last_frame = cursor.last_frame.max(latest.frame);
    }
    FixedFrameSample {
        tick,
        actions,
        overrun,
    }
}

fn sample_action(
    history: &VecDeque<FixedFrameRecord>,
    last_frame: u64,
    action: ActionId,
) -> FixedActionSample {
    let latest = history.iter().rev().find_map(|frame| {
        frame
            .actions
            .iter()
            .rev()
            .find(|record| record.action == action)
    });
    let Some(latest) = latest else {
        return FixedActionSample {
            action,
            value: ActionValue::None,
            button: FixedButtonState::default(),
        };
    };

    let typed_value = if matches!(latest.value, ActionValue::None) {
        history
            .iter()
            .rev()
            .flat_map(|frame| frame.actions.iter().rev())
            .find(|record| record.action == action && !matches!(record.value, ActionValue::None))
            .map_or(&latest.value, |record| &record.value)
    } else {
        &latest.value
    };
    let mut value = if latest.is_delta || !latest.active {
        neutral_value(typed_value)
    } else {
        latest.value.clone()
    };
    let mut button = FixedButtonState::default();
    let mut updated = false;
    for record in history
        .iter()
        .filter(|frame| frame.frame > last_frame)
        .flat_map(|frame| &frame.actions)
        .filter(|record| record.action == action)
    {
        updated = true;
        button.was_released |= record.release_count > 0;
        if !record.active {
            button.press_count = 0;
            if latest.is_delta {
                value = neutral_value(typed_value);
            }
            continue;
        }
        button.press_count = button.press_count.saturating_add(record.press_count);
        if latest.is_delta && record.is_delta {
            add_delta(&mut value, &record.value);
        }
    }
    button.was_pressed = button.press_count > 0;
    button.is_pressed = latest.active && latest.pressed && (!latest.is_delta || updated);
    FixedActionSample {
        action,
        value,
        button,
    }
}

fn add_delta(total: &mut ActionValue, value: &ActionValue) {
    if matches!(total, ActionValue::None) {
        *total = neutral_value(value);
    }
    match (total, value) {
        (ActionValue::Axis(total), ActionValue::Axis(value)) => *total += *value,
        (ActionValue::Vector2(total), ActionValue::Vector2(value)) => {
            for (total, value) in total.iter_mut().zip(value) {
                *total += *value;
            }
        }
        (ActionValue::Vector3(total), ActionValue::Vector3(value)) => {
            for (total, value) in total.iter_mut().zip(value) {
                *total += *value;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "../tests/fixed/history.rs"]
mod tests;
