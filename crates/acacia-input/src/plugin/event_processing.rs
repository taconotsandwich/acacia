use super::*;

#[cfg(feature = "action-maps")]
pub(super) fn detect_scheme(
    events: &[RawInputEvent],
    action_maps: &ActionMapSet,
) -> Option<String> {
    let mut has_keyboard_mouse = false;
    let mut has_gamepad = false;
    let mut has_touch = false;
    let mut event_device_types: Vec<&str> = Vec::new();

    for event in events {
        let Some((device, _control)) = event.control_path.split_once('/') else {
            continue;
        };
        if !event_device_types.contains(&device) {
            event_device_types.push(device);
        }
        match device {
            "Keyboard" | "Mouse" => has_keyboard_mouse = true,
            "Gamepad" => has_gamepad = true,
            "TouchScreen" => has_touch = true,
            _ => {}
        }
    }

    let dominant_device = if has_keyboard_mouse {
        event_device_types
            .iter()
            .copied()
            .find(|device| *device == "Keyboard" || *device == "Mouse")
    } else if has_gamepad {
        Some("Gamepad")
    } else if has_touch {
        Some("TouchScreen")
    } else {
        event_device_types.first().copied()
    };

    let configured_scheme = dominant_device.and_then(|device| {
        action_maps
            .schemes
            .iter()
            .find(|scheme| scheme.devices.iter().any(|configured| configured == device))
            .map(|scheme| scheme.name.as_str())
    });

    let inferred_scheme = if has_touch && !has_keyboard_mouse && !has_gamepad {
        Some("touch")
    } else if has_gamepad && !has_keyboard_mouse {
        Some("gamepad")
    } else if has_keyboard_mouse {
        Some("keyboard_mouse")
    } else {
        None
    };

    configured_scheme
        .or(inferred_scheme)
        .map(std::string::ToString::to_string)
}

#[cfg(feature = "action-maps")]
pub(super) fn apply_detected_scheme(new_scheme: Option<String>, input: &mut InputResource) {
    if let Some(scheme) = new_scheme {
        if input.active_scheme.as_deref() != Some(scheme.as_str()) {
            let old_scheme = input.active_scheme.take();
            input.pending_scheme_changes.push(SchemeChangedEvent {
                old_scheme,
                new_scheme: scheme.clone(),
            });
            input.action_maps.active_scheme = Some(scheme.clone());
            input.active_scheme = Some(scheme);
        }
    }
}

pub fn process_raw_event(
    event: &RawInputEvent,
    raw_state: &mut RawDeviceState,
    interner: &mut ControlPathInterner,
) {
    let parts: Vec<&str> = event.control_path.splitn(2, '/').collect();
    if parts.len() != 2 {
        return;
    }
    let (device_type, control_name) = (parts[0], parts[1]);
    if device_type == "TextInput" {
        raw_state.keyboard.push_text(control_name);
        return;
    }

    let control_id = crate::control_path::ControlId(interner.intern(&event.control_path));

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
    let sub_parts: Vec<&str> = control_name.splitn(2, '/').collect();
    match sub_parts[0] {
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
            let control = sub_parts.get(1).copied().unwrap_or("");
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
