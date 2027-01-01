use super::*;
#[cfg(feature = "action-maps")]
use crate::mapping::ControlScheme;

/// The user's scheme: the scheme of the device it pressed last; else, once
/// it has pressed, its current scheme while connected; else the default
/// when connected; else the first declared scheme connected. A required
/// layout matches the layouts that extend it.
#[cfg(feature = "action-maps")]
pub(super) fn detect_scheme(
    events: &[RawInputEvent],
    interner: &ControlPathInterner,
    action_maps: &ActionMapSet,
    layouts: &crate::layout::LayoutTable,
    active_scheme: Option<&str>,
    devices: &[(InputDeviceId, std::borrow::Cow<'static, str>)],
    scheme_used: bool,
) -> (Option<String>, bool) {
    let available = |scheme: &&ControlScheme| scheme.is_connected(layouts, devices);
    for event in presses(events, interner, scheme_used) {
        let Some((_, layout)) = devices.iter().find(|(id, _)| *id == event.device_id) else {
            continue;
        };
        if let Some(scheme) = action_maps
            .schemes
            .iter()
            .filter(available)
            .find(|scheme| scheme.takes(layouts, layout))
        {
            return (Some(scheme.name.clone()), true);
        }
    }
    let selected = action_maps
        .schemes
        .iter()
        .filter(available)
        .find(|scheme| scheme_used && active_scheme == Some(scheme.name.as_str()))
        .or_else(|| {
            action_maps
                .schemes
                .iter()
                .filter(available)
                .find(|scheme| scheme.default)
        })
        .or_else(|| action_maps.schemes.iter().find(available))
        .map(|scheme| scheme.name.clone());
    (selected, scheme_used)
}

/// The events in which the user takes up a device, newest first: each
/// press, and once the user has pressed (`pressed`, or a press among
/// `events`) each control off rest, so a stick moved after a press counts.
#[cfg(feature = "action-maps")]
pub(super) fn presses<'a>(
    events: &'a [RawInputEvent],
    interner: &'a ControlPathInterner,
    pressed: bool,
) -> impl Iterator<Item = &'a RawInputEvent> {
    let path = move |event: &RawInputEvent| interner.resolve(event.control.0).unwrap_or_default();
    let is_press = move |event: &RawInputEvent| {
        matches!(event.value, InputValue::Button(true))
            || (matches!(event.value, InputValue::Axis(value) if value == 1.0)
                && path(event).starts_with("TouchScreen/Finger")
                && path(event).ends_with("/Phase"))
    };
    let has_press = pressed || events.iter().any(is_press);
    events
        .iter()
        .rev()
        .filter(move |event| is_press(event) || (has_press && event.value.button()))
}

#[cfg(feature = "action-maps")]
pub(super) fn apply_detected_scheme(
    new_scheme: Option<String>,
    handle: crate::InputUser,
    state: &mut crate::users::UserState,
    frame: u64,
) {
    if state.active_scheme == new_scheme {
        return;
    }
    let previous = std::mem::replace(&mut state.active_scheme, new_scheme.clone());
    state.pending_scheme_changes.push(ControlSchemeChanged {
        user: handle,
        previous: ControlScheme::named(previous.unwrap_or_default()),
        current: ControlScheme::named(new_scheme.unwrap_or_default()),
        frame,
    });
}

pub fn process_raw_event(event: &RawInputEvent, raw_state: &mut RawDeviceState, interner: &ControlPathInterner) {
    let Some((device_type, control_name)) = interner.resolve(event.control.0).and_then(|path| path.split_once('/'))
    else {
        return;
    };
    let control_id = event.control;

    match device_type {
        "Keyboard" => match &event.value {
            InputValue::Button(true) => raw_state.keyboard.press(control_id),
            InputValue::Button(false) => raw_state.keyboard.release(control_id),
            _ => {}
        },
        "Mouse" => match control_name {
            "Delta" => {
                if let InputValue::Vector2(value) = &event.value {
                    raw_state.mouse.delta[0] += value.x;
                    raw_state.mouse.delta[1] += value.y;
                }
            }
            "ScrollDelta" => {
                if let InputValue::Vector2(value) = &event.value {
                    raw_state.mouse.scroll_delta = value.to_array();
                }
            }
            "Position" => {
                if let InputValue::Vector2(value) = &event.value {
                    raw_state.mouse.position = value.to_array();
                }
            }
            _ => match &event.value {
                InputValue::Button(true) => raw_state.mouse.press(control_id),
                InputValue::Button(false) => raw_state.mouse.release(control_id),
                _ => {}
            },
        },
        "Gamepad" => {
            let gamepad = if let Some(position) = raw_state
                .gamepads
                .iter()
                .position(|gamepad| gamepad.device_id == event.device_id)
            {
                &mut raw_state.gamepads[position]
            } else {
                raw_state.connect_gamepad(
                    event.device_id,
                    "Gamepad".to_string(),
                    crate::types::GamepadModel::Generic,
                );
                raw_state.gamepads.last_mut().unwrap()
            };
            if !gamepad.connected {
                return;
            }
            match &event.value {
                InputValue::None => {}
                InputValue::Button(true) => gamepad.press(control_id),
                InputValue::Button(false) => gamepad.release(control_id),
                InputValue::Axis(value) => gamepad.set_axis(control_id, *value),
                InputValue::Vector2(_)
                | InputValue::Vector3(_)
                | InputValue::Quaternion(_)
                | InputValue::Pose { .. }
                | InputValue::Custom { .. } => {}
            }
        }
        "TouchScreen" => process_touch_event(control_name, &event.value, raw_state),
        _ => raw_state.set_generic(control_id, event.value.clone()),
    }
}

fn process_touch_event(control_name: &str, value: &InputValue, raw_state: &mut RawDeviceState) {
    let (segment, control) = control_name.split_once('/').unwrap_or((control_name, ""));
    match segment {
        "TouchCount" => {
            if let InputValue::Axis(value) = value {
                raw_state.touch.touch_count = *value as u32;
            }
        }
        finger_segment => {
            let Some(index) = finger_segment
                .strip_prefix("Finger")
                .and_then(|value| value.parse::<usize>().ok())
            else {
                return;
            };
            if index >= crate::raw::touch::MAX_FINGERS {
                return;
            }
            if control == "Phase" {
                if let InputValue::Axis(value) = value {
                    let phase = crate::raw::touch::phase_from_control(*value);
                    raw_state.touch.set_phase(index, phase);
                }
                return;
            }
            let finger = &mut raw_state.touch.fingers[index];
            match control {
                "Position" => {
                    if let InputValue::Vector2(value) = value {
                        finger.position = value.to_array();
                    }
                }
                "Delta" => {
                    if let InputValue::Vector2(value) = value {
                        finger.delta[0] += value.x;
                        finger.delta[1] += value.y;
                    }
                }
                "Pressure" => {
                    if let InputValue::Axis(value) = value {
                        finger.pressure = *value;
                    }
                }
                "Radius" => {
                    if let InputValue::Axis(value) = value {
                        finger.radius = *value;
                    }
                }
                _ => {}
            }
        }
    }
}
