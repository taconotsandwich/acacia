use super::*;

impl InputResource {
    /// Run one tick of the input pipeline: poll provider, update raw state,
    /// resolve bindings, enforce consume_all contexts, and capture a snapshot.
    ///
    /// This is the same logic as the `input_poll` system, extracted so that
    /// callers without an ECS scheduler (e.g. the editor) can drive the
    /// pipeline directly.
    pub fn poll_tick(&mut self, delta: f64) -> Result<(), InputPollError> {
        // 1. Check for injected FrameInput -- bypass polling if present
        #[cfg(feature = "action-maps")]
        {
            if let Some(frame_input) = self.injected_frame.as_ref() {
                validate_frame_input(&self.action_maps, frame_input)?;
            }
            if let Some(mut frame_input) = self.injected_frame.take() {
                self.frame += 1;
                self.time += delta;
                self.frame_delta = delta;
                self.pending_scheme_changes.clear();
                self.pending_action_events.clear();
                normalize_frame_input(&self.action_maps, &mut frame_input);
                inject(&frame_input, &mut self.intent_log);
                self.push_snapshot(frame_input);
                return Ok(());
            }
        }

        // 2. Poll provider events. A malformed event is logged and skipped on
        // its own, so the valid events of the same poll still apply.
        self.scratch.events.clear();
        self.scratch.text_events.clear();
        self.providers
            .poll(&mut self.scratch.events, &mut self.scratch.text_events);
        self.rejected_events.clear();
        #[cfg(feature = "action-maps")]
        let action_maps = &self.action_maps;
        let rejected_events = &mut self.rejected_events;
        self.scratch.events.retain(|event| {
            #[cfg(feature = "action-maps")]
            let checked = validate_raw_event_value(action_maps, event);
            #[cfg(not(feature = "action-maps"))]
            let checked = validate_raw_event_finite(event);
            match checked {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "Skipped malformed input event");
                    rejected_events.push(error);
                    false
                }
            }
        });

        // 3. Advance the frame.
        self.frame += 1;
        self.time += delta;
        self.frame_delta = delta;
        #[cfg(feature = "action-maps")]
        {
            self.pending_action_events.clear();
        }
        self.raw_state.begin_frame();
        for event in self.scratch.text_events.drain(..) {
            self.raw_state.keyboard.push_text_event(event);
        }

        // 4. Normalize valid provider events.
        #[cfg(feature = "action-maps")]
        for event in &mut self.scratch.events {
            event.value = self
                .action_maps
                .normalize_action_value(std::mem::take(&mut event.value));
        }

        if !self.scratch.events.is_empty() {
            tracing::debug!(
                "[input-diag] poll_tick frame={}: {} raw event(s)",
                self.frame,
                self.scratch.events.len()
            );
        }

        // 4.5. Detect device connect/disconnect
        self.pending_device_connected.clear();
        self.pending_device_disconnected.clear();
        self.known_devices.retain(|device_id, known| {
            if self
                .providers
                .devices()
                .iter()
                .any(|device| device.id == *device_id)
            {
                return true;
            }
            self.pending_device_disconnected
                .push(DeviceDisconnectedEvent {
                    device_id: *device_id,
                    device_type: known.device_type.to_string(),
                    device_name: known.name.clone(),
                });
            self.raw_state.disconnect_gamepad(*device_id);
            false
        });
        for device in self.providers.devices() {
            if self.known_devices.contains_key(&device.id) {
                continue;
            }
            if device.device_type == "Gamepad" {
                self.raw_state.connect_gamepad(
                    device.id,
                    device.name.clone(),
                    self.providers.gamepad_model(device.id),
                );
            }
            self.pending_device_connected.push(DeviceConnectedEvent {
                device_id: device.id,
                device_type: device.device_type.to_string(),
                device_name: device.name.clone(),
            });
            self.known_devices.insert(
                device.id,
                KnownDevice {
                    device_type: device.device_type,
                    name: device.name.clone(),
                },
            );
        }

        // 4.7. Poll rebind state
        #[cfg(feature = "action-maps")]
        if self.rebind.is_active() {
            self.last_rebind_status = Some(self.rebind.poll(&self.scratch.events, self.time));
        } else {
            self.last_rebind_status = None;
        }

        // 4.8. Touch simulation: mirror mouse to virtual touch
        #[cfg(feature = "action-maps")]
        if self.simulate_touch {
            self.scratch.synthetic_events.clear();
            let touch_device = DeviceId(u32::MAX);
            for event in &self.scratch.events {
                match event.control_path.as_str() {
                    "Mouse/Position" => {
                        if let ActionValue::Vector2(v) = &event.value {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Position".to_string(),
                                value: ActionValue::Vector2(*v),
                            });
                        }
                    }
                    "Mouse/Delta" => {
                        if let ActionValue::Vector2(v) = &event.value {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Delta".to_string(),
                                value: ActionValue::Vector2(*v),
                            });
                        }
                    }
                    "Mouse/LeftButton" => match &event.value {
                        ActionValue::Bool(true) => {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Phase".to_string(),
                                value: ActionValue::Axis(1.0), // Began
                            });
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Pressure".to_string(),
                                value: ActionValue::Axis(1.0),
                            });
                        }
                        ActionValue::Bool(false) => {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Phase".to_string(),
                                value: ActionValue::Axis(4.0), // Ended
                            });
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            self.scratch
                .events
                .append(&mut self.scratch.synthetic_events);
        }

        // Select the scheme and active maps before sampling button changes,
        // so both edges of a short click use the same action/context policy.
        #[cfg(feature = "action-maps")]
        {
            let detected_scheme = detect_scheme(&self.scratch.events, &self.action_maps);
            apply_detected_scheme(detected_scheme, self);
            self.context_stack
                .active_maps_into(&mut self.scratch.active_maps_owned);
            self.cancel_inactive_maps();
        }

        // 5. Preserve ordered button transitions before their final held state
        // overwrites an earlier edge. Value actions still resolve once per tick.
        for event in &self.scratch.events {
            process_raw_event(event, &mut self.raw_state, &mut self.interner);
            #[cfg(feature = "action-maps")]
            if matches!(event.value, ActionValue::Bool(_)) {
                resolve_bindings_for_map_names(
                    &self.action_maps,
                    &self.scratch.active_maps_owned,
                    &self.raw_state,
                    &self.interner,
                    &mut self.intent_log,
                    &mut self.accessibility,
                    self.time,
                    self.frame,
                    &mut self.prev_values,
                    &mut self.pending_action_events,
                    &mut self.interaction_states,
                    0.0,
                    true,
                );
            }
        }

        // Steps 6 to 9 are action resolution: scheme detection, binding
        // resolution, consume_all contexts and the frame snapshot. A build
        // without action maps stops at raw device state.
        #[cfg(feature = "action-maps")]
        {
            // 7. Resolve held buttons, timed interactions and value actions.
            resolve_bindings_for_map_names(
                &self.action_maps,
                &self.scratch.active_maps_owned,
                &self.raw_state,
                &self.interner,
                &mut self.intent_log,
                &mut self.accessibility,
                self.time,
                self.frame,
                &mut self.prev_values,
                &mut self.pending_action_events,
                &mut self.interaction_states,
                delta,
                false,
            );

            if !self.pending_action_events.is_empty() {
                tracing::debug!(
                    "[input-diag] {} action event(s) resolved this frame",
                    self.pending_action_events.len()
                );
            }

            // 8. Enforce consume_all contexts
            for ctx in self.context_stack.iter() {
                if ctx.descriptor.consume_all {
                    self.action_maps.active_action_ids_for_map_names_into(
                        &ctx.descriptor.maps,
                        &mut self.scratch.consume_all_action_ids,
                    );
                    self.intent_log
                        .consume_all_for_context(&self.scratch.consume_all_action_ids, self.frame);
                }
            }
            self.scratch.consume_all_action_ids.clear();

            // 9. Capture a frame snapshot and push to rolling history
            self.capture_current_frame();
        }
        Ok(())
    }

    #[cfg(feature = "action-maps")]
    fn cancel_inactive_maps(&mut self) {
        cancel_inactive_bindings(
            &self.action_maps,
            &self.scratch.active_maps_owned,
            &mut self.intent_log,
            &mut self.accessibility,
            &mut self.prev_values,
            &mut self.interaction_states,
            &mut self.pending_action_events,
            self.time,
            self.frame,
        );
    }

    #[cfg(feature = "action-maps")]
    fn capture_current_frame(&mut self) {
        self.action_maps.active_action_ids_for_map_names_into(
            &self.scratch.active_maps_owned,
            &mut self.scratch.active_action_ids,
        );
        for event in &self.pending_action_events {
            if !self.scratch.active_action_ids.contains(&event.action_id) {
                self.scratch.active_action_ids.push(event.action_id);
            }
        }
        let snapshot = capture(
            &self.intent_log,
            &self.scratch.active_action_ids,
            self.frame,
            self.time,
        );
        self.push_snapshot(snapshot);
    }

    /// Advance the input frame from the current raw device state without polling
    /// providers or clearing raw edges.
    ///
    /// Editor play mode uses this after it has applied a queued virtual
    /// keyboard/mouse frame. It intentionally runs the same action-map
    /// resolution and snapshot path as [`poll_tick`](Self::poll_tick), so
    /// scripts reading `InputAction` and scripts reading raw controls observe the
    /// same frame.
    #[cfg(feature = "action-maps")]
    pub fn resolve_current_raw_state(&mut self, delta: f64) {
        self.frame += 1;
        self.time += delta;
        self.frame_delta = delta;

        self.pending_action_events.clear();

        if let Some(mut frame_input) = self.injected_frame.take() {
            filter_valid_frame_input(&self.action_maps, &mut frame_input);
            inject(&frame_input, &mut self.intent_log);
            self.push_snapshot(frame_input);
            return;
        }

        self.pending_device_connected.clear();
        self.pending_device_disconnected.clear();

        if self.rebind.is_active() {
            self.last_rebind_status = Some(self.rebind.poll(&[], self.time));
        } else {
            self.last_rebind_status = None;
        }

        self.context_stack
            .active_maps_into(&mut self.scratch.active_maps_owned);
        self.cancel_inactive_maps();

        resolve_bindings_for_map_names(
            &self.action_maps,
            &self.scratch.active_maps_owned,
            &self.raw_state,
            &self.interner,
            &mut self.intent_log,
            &mut self.accessibility,
            self.time,
            self.frame,
            &mut self.prev_values,
            &mut self.pending_action_events,
            &mut self.interaction_states,
            delta,
            false,
        );

        for ctx in self.context_stack.iter() {
            if ctx.descriptor.consume_all {
                self.action_maps.active_action_ids_for_map_names_into(
                    &ctx.descriptor.maps,
                    &mut self.scratch.consume_all_action_ids,
                );
                self.intent_log
                    .consume_all_for_context(&self.scratch.consume_all_action_ids, self.frame);
            }
        }
        self.scratch.consume_all_action_ids.clear();

        self.capture_current_frame();
    }
}

/// Rejects NaN and infinite components, which no control can report and which
/// would otherwise poison every processor and interaction downstream.
fn validate_raw_event_finite(event: &RawInputEvent) -> Result<(), InputPollError> {
    let finite = match &event.value {
        ActionValue::None | ActionValue::Bool(_) => true,
        ActionValue::Axis(value) => value.is_finite(),
        ActionValue::Vector2(value) => value.iter().all(|v| v.is_finite()),
        ActionValue::Vector3(value) => value.iter().all(|v| v.is_finite()),
        ActionValue::Quaternion(value) => value.iter().all(|v| v.is_finite()),
        ActionValue::Pose { position, rotation } => position
            .iter()
            .chain(rotation.iter())
            .all(|v| v.is_finite()),
        ActionValue::Custom {
            actuation_amount, ..
        } => actuation_amount.is_finite(),
    };
    if finite {
        Ok(())
    } else {
        Err(InputPollError::NonFiniteValue {
            location: InputValueLocation::RawEvent {
                control_path: event.control_path.clone(),
            },
        })
    }
}

#[cfg(feature = "action-maps")]
fn validate_raw_event_value(
    action_maps: &ActionMapSet,
    event: &RawInputEvent,
) -> Result<(), InputPollError> {
    validate_raw_event_finite(event)?;
    match &event.value {
        ActionValue::Custom {
            type_id,
            schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } => validate_custom_value(
            action_maps,
            InputValueLocation::RawEvent {
                control_path: event.control_path.clone(),
            },
            *type_id,
            *schema_hash,
            bytes,
        ),
        _ => Ok(()),
    }
}

#[cfg(feature = "action-maps")]
fn validate_frame_input(
    action_maps: &ActionMapSet,
    frame_input: &FrameInput,
) -> Result<(), InputPollError> {
    for state in &frame_input.actions {
        validate_frame_action(action_maps, state)?;
    }
    Ok(())
}

#[cfg(feature = "action-maps")]
fn validate_frame_action(
    action_maps: &ActionMapSet,
    state: &crate::snapshot::FrameActionState,
) -> Result<(), InputPollError> {
    let location = InputValueLocation::InjectedAction {
        action_id: state.action_id,
    };
    if let ActionValue::Custom {
        type_id,
        schema_hash,
        actuated: _,
        actuation_amount: _,
        bytes,
    } = &state.value
    {
        validate_custom_value(action_maps, location, *type_id, *schema_hash, bytes)?;
    }
    if let Some(expected) = action_maps.action_value_type(state.action_id) {
        if !action_maps.validate_action_value(expected, &state.value) {
            return Err(InputPollError::InjectedActionValueTypeMismatch {
                action_id: state.action_id,
                expected: expected.clone(),
                actual: action_value_type(action_maps, &state.value),
            });
        }
    }
    Ok(())
}

#[cfg(feature = "action-maps")]
fn validate_custom_value(
    action_maps: &ActionMapSet,
    location: InputValueLocation,
    type_id: u64,
    schema_hash: u64,
    bytes: &[u8],
) -> Result<(), InputPollError> {
    let Some(schema) = action_maps.custom_value_schema(type_id) else {
        return Err(InputPollError::UnregisteredCustomValue { location, type_id });
    };
    if schema.schema_hash != schema_hash {
        return Err(InputPollError::CustomValueSchemaHashMismatch {
            location,
            value_type: schema.name.clone(),
            type_id,
            expected: schema.schema_hash,
            actual: schema_hash,
        });
    }
    let expected = schema.payload_size as usize;
    if expected != bytes.len() {
        return Err(InputPollError::CustomValuePayloadSizeMismatch {
            location,
            value_type: schema.name.clone(),
            type_id,
            expected,
            actual: bytes.len(),
        });
    }
    Ok(())
}

#[cfg(feature = "action-maps")]
fn action_value_type(action_maps: &ActionMapSet, value: &ActionValue) -> ActionValueType {
    match value {
        ActionValue::None => ActionValueType::None,
        ActionValue::Bool(_) => ActionValueType::Button,
        ActionValue::Axis(_) => ActionValueType::Axis,
        ActionValue::Vector2(_) => ActionValueType::Vector2,
        ActionValue::Vector3(_) => ActionValueType::Vector3,
        ActionValue::Quaternion(_) => ActionValueType::Quaternion,
        ActionValue::Pose { .. } => ActionValueType::Pose,
        ActionValue::Custom { type_id, .. } => action_maps
            .custom_value_schema(*type_id)
            .map(|schema| ActionValueType::Custom(schema.name.clone()))
            .unwrap_or_else(|| ActionValueType::Custom(format!("type-id-{type_id}"))),
    }
}

#[cfg(feature = "action-maps")]
fn normalize_frame_input(action_maps: &ActionMapSet, frame_input: &mut FrameInput) {
    for state in &mut frame_input.actions {
        state.value = action_maps.normalize_action_value(std::mem::take(&mut state.value));
    }
}

#[cfg(feature = "action-maps")]
fn filter_valid_frame_input(action_maps: &ActionMapSet, frame_input: &mut FrameInput) {
    frame_input
        .actions
        .retain_mut(|state| match validate_frame_action(action_maps, state) {
            Ok(()) => {
                state.value = action_maps.normalize_action_value(std::mem::take(&mut state.value));
                true
            }
            Err(error) => {
                tracing::warn!(?error, "Rejected malformed injected input action");
                false
            }
        });
}
