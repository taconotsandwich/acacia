use super::*;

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
    devices: &[(DeviceId, &'static str)],
    scheme_used: bool,
) -> (Option<String>, bool) {
    let available = |scheme: &&crate::mapping::ControlScheme| scheme.is_connected(layouts, devices);
    let path = |event: &RawInputEvent| interner.resolve(event.control.0).unwrap_or_default();
    let is_press = |event: &RawInputEvent| {
        matches!(event.value, ActionValue::Bool(true))
            || (matches!(event.value, ActionValue::Axis(value) if value == 1.0)
                && path(event).starts_with("TouchScreen/Finger")
                && path(event).ends_with("/Phase"))
    };
    let has_press = scheme_used || events.iter().any(is_press);
    let presses = events
        .iter()
        .rev()
        .filter(|event| is_press(event) || (has_press && event.value.as_bool()));
    for event in presses {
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
    let old_scheme = std::mem::replace(&mut state.active_scheme, new_scheme.clone());
    state.pending_scheme_changes.push(SchemeChangedEvent {
        user: handle,
        old_scheme,
        new_scheme: new_scheme.unwrap_or_default(),
        frame,
    });
}

pub fn process_raw_event(
    event: &RawInputEvent,
    raw_state: &mut RawDeviceState,
    interner: &ControlPathInterner,
) {
    let Some((device_type, control_name)) = interner
        .resolve(event.control.0)
        .and_then(|path| path.split_once('/'))
    else {
        return;
    };
    let control_id = event.control;

    match device_type {
        "Keyboard" => match &event.value {
            ActionValue::Bool(true) => raw_state.keyboard.press(control_id),
            ActionValue::Bool(false) => raw_state.keyboard.release(control_id),
            _ => {}
        },
        "Mouse" => match control_name {
            "Delta" => {
                if let ActionValue::Vector2(value) = &event.value {
                    raw_state.mouse.delta[0] += value[0];
                    raw_state.mouse.delta[1] += value[1];
                }
            }
            "ScrollDelta" => {
                if let ActionValue::Vector2(value) = &event.value {
                    raw_state.mouse.scroll_delta = *value;
                }
            }
            "Position" => {
                if let ActionValue::Vector2(value) = &event.value {
                    raw_state.mouse.position = *value;
                }
            }
            _ => match &event.value {
                ActionValue::Bool(true) => raw_state.mouse.press(control_id),
                ActionValue::Bool(false) => raw_state.mouse.release(control_id),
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
                ActionValue::None => {}
                ActionValue::Bool(true) => gamepad.press(control_id),
                ActionValue::Bool(false) => gamepad.release(control_id),
                ActionValue::Axis(value) => gamepad.set_axis(control_id, *value),
                ActionValue::Vector2(_)
                | ActionValue::Vector3(_)
                | ActionValue::Quaternion(_)
                | ActionValue::Pose { .. }
                | ActionValue::Custom { .. } => {}
            }
        }
        "TouchScreen" => process_touch_event(control_name, &event.value, raw_state),
        _ => raw_state.set_generic(control_id, event.value.clone()),
    }
}

fn process_touch_event(control_name: &str, value: &ActionValue, raw_state: &mut RawDeviceState) {
    let (segment, control) = control_name.split_once('/').unwrap_or((control_name, ""));
    match segment {
        "TouchCount" => {
            if let ActionValue::Axis(value) = value {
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
            let finger = &mut raw_state.touch.fingers[index];
            match control {
                "Position" => {
                    if let ActionValue::Vector2(value) = value {
                        finger.position = *value;
                    }
                }
                "Delta" => {
                    if let ActionValue::Vector2(value) = value {
                        finger.delta[0] += value[0];
                        finger.delta[1] += value[1];
                    }
                }
                "Pressure" => {
                    if let ActionValue::Axis(value) = value {
                        finger.pressure = *value;
                    }
                }
                "Phase" => {
                    if let ActionValue::Axis(value) = value {
                        finger.phase = match *value as i32 {
                            1 => crate::raw::touch::TouchPhase::Began,
                            2 => crate::raw::touch::TouchPhase::Moved,
                            3 => crate::raw::touch::TouchPhase::Stationary,
                            4 => crate::raw::touch::TouchPhase::Ended,
                            5 => crate::raw::touch::TouchPhase::Canceled,
                            _ => crate::raw::touch::TouchPhase::None,
                        };
                        if finger.phase == crate::raw::touch::TouchPhase::Began {
                            finger.delta = [0.0; 2];
                        }
                        update_touch_count(&mut raw_state.touch);
                    }
                }
                "Radius" => {
                    if let ActionValue::Axis(value) = value {
                        finger.radius = *value;
                    }
                }
                _ => {}
            }
        }
    }
}

fn update_touch_count(touch: &mut crate::raw::touch::TouchState) {
    touch.touch_count = touch
        .fingers
        .iter()
        .filter(|finger| {
            matches!(
                finger.phase,
                crate::raw::touch::TouchPhase::Began
                    | crate::raw::touch::TouchPhase::Moved
                    | crate::raw::touch::TouchPhase::Stationary
            )
        })
        .count() as u32;
}
