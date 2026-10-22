use crate::control_path::{ControlId, ControlPathInterner, DeviceId};
use crate::provider::RawInputEvent;
use crate::raw::RawDeviceState;
use crate::types::ActionValue;

const LEFT_STICK: [&str; 6] = [
    "Gamepad/LeftStick",
    "Gamepad/LeftStickX",
    "Gamepad/LeftStickY",
    "Gamepad/axis/LeftStick",
    "Gamepad/axis/LeftStickX",
    "Gamepad/axis/LeftStickY",
];
const RIGHT_STICK: [&str; 6] = [
    "Gamepad/RightStick",
    "Gamepad/RightStickX",
    "Gamepad/RightStickY",
    "Gamepad/axis/RightStick",
    "Gamepad/axis/RightStickX",
    "Gamepad/axis/RightStickY",
];

pub(crate) fn stick_candidate(
    event: &RawInputEvent,
    previous: &RawDeviceState,
    interner: &ControlPathInterner,
) -> Option<RawInputEvent> {
    let (paths, axis) = stick_path(&event.control_path)?;
    let axis = axis?;
    let ActionValue::Axis(incoming) = &event.value else {
        return None;
    };

    let mut value = read_stick(paths[0], event.device_id, previous, interner)?;
    value[axis] = *incoming;
    Some(RawInputEvent {
        device_id: event.device_id,
        control_path: paths[0].to_owned(),
        value: ActionValue::Vector2(value),
    })
}

pub(crate) fn read_stick(
    path: &str,
    device: DeviceId,
    previous: &RawDeviceState,
    interner: &ControlPathInterner,
) -> Option<[f32; 2]> {
    let (paths, None) = stick_path(path)? else {
        return None;
    };
    let mut value = [0.0; 2];
    if let Some(pad) = previous
        .gamepads
        .iter()
        .find(|pad| pad.connected && pad.device_id == device)
    {
        for (component, value) in value.iter_mut().enumerate() {
            *value = [paths[component + 1], paths[component + 4]]
                .into_iter()
                .find_map(|path| {
                    let id = ControlId(interner.lookup(path)?);
                    pad.axes.get(&id).copied()
                })
                .unwrap_or(0.0);
        }
    }
    Some(value)
}

pub(crate) fn mask_paths(path: &str) -> Vec<String> {
    match stick_path(path) {
        Some((paths, None)) => paths.iter().map(|path| (*path).to_owned()).collect(),
        Some((paths, Some(axis))) => vec![paths[axis + 1].to_owned(), paths[axis + 4].to_owned()],
        None => match gamepad_control(path) {
            Some(control) => vec![
                format!("Gamepad/{control}"),
                format!("Gamepad/axis/{control}"),
            ],
            None => vec![path.to_owned()],
        },
    }
}

pub(crate) fn candidate_for_path(
    path: &str,
    event: &RawInputEvent,
    previous: &RawDeviceState,
    interner: &ControlPathInterner,
) -> Option<ActionValue> {
    if path == event.control_path {
        return Some(event.value.clone());
    }
    if let (Some(target), Some(incoming)) =
        (gamepad_control(path), gamepad_control(&event.control_path))
    {
        if target == incoming {
            return Some(event.value.clone());
        }
    }

    let (target_paths, target_axis) = stick_path(path)?;
    let (incoming_paths, incoming_axis) = stick_path(&event.control_path)?;
    if target_paths[0] != incoming_paths[0] {
        return None;
    }
    match (target_axis, incoming_axis, &event.value) {
        (None, Some(_), ActionValue::Axis(_)) => {
            stick_candidate(event, previous, interner).map(|candidate| candidate.value)
        }
        (Some(axis), None, ActionValue::Vector2(value)) => Some(ActionValue::Axis(value[axis])),
        _ => None,
    }
}

fn gamepad_control(path: &str) -> Option<&str> {
    let control = path.strip_prefix("Gamepad/")?;
    Some(control.strip_prefix("axis/").unwrap_or(control))
}

fn stick_path(path: &str) -> Option<(&'static [&'static str; 6], Option<usize>)> {
    for paths in [&LEFT_STICK, &RIGHT_STICK] {
        if let Some(index) = paths.iter().position(|candidate| *candidate == path) {
            let axis = match index % 3 {
                1 => Some(0),
                2 => Some(1),
                _ => None,
            };
            return Some((paths, axis));
        }
    }
    None
}

#[cfg(test)]
#[path = "../tests/rebind/capture.rs"]
mod tests;
