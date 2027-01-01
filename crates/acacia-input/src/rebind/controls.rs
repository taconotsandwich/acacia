use crate::control_path::{ControlId, ControlPathInterner, InputDeviceId};
use crate::provider::RawInputEvent;
use crate::raw::RawDeviceState;
use crate::types::InputValue;
use acacia_core::Vector2;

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

/// The whole-stick event an axis event of a stick makes, with the stick's
/// other axis as `previous` has it.
pub(crate) fn stick_candidate(
    event: &RawInputEvent,
    previous: &RawDeviceState,
    interner: &mut ControlPathInterner,
) -> Option<RawInputEvent> {
    let path = interner.resolve(event.control.0)?;
    let (stick, value) = stick_value(path, event, previous, interner)?;
    Some(RawInputEvent {
        device_id: event.device_id,
        control: ControlId(interner.intern(stick)),
        value: InputValue::Vector2(Vector2::from_array(value)),
    })
}

fn stick_value(
    path: &str,
    event: &RawInputEvent,
    previous: &RawDeviceState,
    interner: &ControlPathInterner,
) -> Option<(&'static str, [f32; 2])> {
    let (paths, axis) = stick_path(path)?;
    let axis = axis?;
    let InputValue::Axis(incoming) = &event.value else {
        return None;
    };
    let mut value = read_stick(paths[0], event.device_id, previous, interner)?;
    value[axis] = *incoming;
    Some((paths[0], value))
}

pub(crate) fn read_stick(
    path: &str,
    device: InputDeviceId,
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
            Some(control) => vec![format!("Gamepad/{control}"), format!("Gamepad/axis/{control}")],
            None => vec![path.to_owned()],
        },
    }
}

pub(crate) fn candidate_for_path(
    path: &str,
    event: &RawInputEvent,
    previous: &RawDeviceState,
    interner: &ControlPathInterner,
) -> Option<InputValue> {
    let incoming = interner.resolve(event.control.0)?;
    if path == incoming {
        return Some(event.value.clone());
    }
    if let (Some(target), Some(incoming)) = (gamepad_control(path), gamepad_control(incoming))
        && target == incoming
    {
        return Some(event.value.clone());
    }

    let (target_paths, target_axis) = stick_path(path)?;
    let (incoming_paths, incoming_axis) = stick_path(incoming)?;
    if target_paths[0] != incoming_paths[0] {
        return None;
    }
    match (target_axis, incoming_axis, &event.value) {
        (None, Some(_), InputValue::Axis(_)) => stick_value(incoming, event, previous, interner)
            .map(|(_, value)| InputValue::Vector2(Vector2::from_array(value))),
        (Some(axis), None, InputValue::Vector2(value)) => Some(InputValue::Axis(value.to_array()[axis])),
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
