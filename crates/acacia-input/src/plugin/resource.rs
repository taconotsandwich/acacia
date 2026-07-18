use super::*;

impl InputResource {
    /// Run one tick of the input pipeline: poll provider, update raw state,
    /// resolve bindings, enforce consume_all contexts, and capture a snapshot.
    ///
    /// This is the same logic as the `input_poll` system, extracted so that
    /// callers without an ECS scheduler (e.g. the editor) can drive the
    /// pipeline directly.
    pub fn poll_tick(&mut self) {
        // 1. Increment frame / time
        self.frame += 1;
        self.time += self.tick_rate;

        // Clear pending events from previous frame
        self.pending_scheme_changes.clear();
        self.pending_action_events.clear();

        // 2. Check for injected FrameInput -- bypass polling if present
        if let Some(mut frame_input) = self.injected_frame.take() {
            filter_valid_frame_input(&self.action_maps, &mut frame_input);
            inject(&frame_input, &mut self.intent_log);
            self.push_snapshot(frame_input);
            return;
        }

        // 3. Begin frame on raw state (clears per-frame sets)
        self.raw_state.begin_frame();

        // 4. Poll provider for new events
        self.scratch.events.clear();
        self.providers.poll(&mut self.scratch.events);
        self.scratch
            .events
            .retain(|event| validate_raw_event_value(&self.action_maps, event));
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
        self.scratch.current_device_ids.clear();
        self.scratch
            .current_device_ids
            .extend(self.providers.devices().iter().map(|d| d.id));
        for device in self.providers.devices() {
            if !self.known_device_ids.contains(&device.id) {
                self.pending_device_connected.push(DeviceConnectedEvent {
                    device_type: device.device_type.to_string(),
                    device_name: device.name.clone(),
                });
            }
        }
        for &old_id in &self.known_device_ids {
            if !self.scratch.current_device_ids.contains(&old_id) {
                self.pending_device_disconnected
                    .push(DeviceDisconnectedEvent {
                        device_type: "Unknown".to_string(),
                        device_name: String::new(),
                    });
            }
        }
        std::mem::swap(
            &mut self.known_device_ids,
            &mut self.scratch.current_device_ids,
        );

        // 4.7. Poll rebind state
        if self.rebind.is_active() {
            self.last_rebind_status = Some(self.rebind.poll(&self.scratch.events, self.time));
        } else {
            self.last_rebind_status = None;
        }

        // 4.8. Touch simulation: mirror mouse to virtual touch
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

        // 5. Translate raw events into raw device state
        for event in &self.scratch.events {
            process_raw_event(event, &mut self.raw_state, &mut self.interner);
        }

        // 6. Detect dominant device type and update active scheme if changed
        let detected_scheme = detect_scheme(&self.scratch.events, &self.action_maps);
        apply_detected_scheme(detected_scheme, self);

        // 7. Resolve bindings into the intent log
        self.context_stack
            .active_maps_into(&mut self.scratch.active_maps_owned);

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
            self.tick_rate,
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
        self.action_maps.active_action_ids_for_map_names_into(
            &self.scratch.active_maps_owned,
            &mut self.scratch.active_action_ids,
        );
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
    pub fn resolve_current_raw_state(&mut self) {
        self.frame += 1;
        self.time += self.tick_rate;

        self.pending_scheme_changes.clear();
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
            self.tick_rate,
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

        self.action_maps.active_action_ids_for_map_names_into(
            &self.scratch.active_maps_owned,
            &mut self.scratch.active_action_ids,
        );
        let snapshot = capture(
            &self.intent_log,
            &self.scratch.active_action_ids,
            self.frame,
            self.time,
        );
        self.push_snapshot(snapshot);
    }
}

fn validate_raw_event_value(action_maps: &ActionMapSet, event: &RawInputEvent) -> bool {
    match &event.value {
        ActionValue::Custom {
            type_id,
            schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } => {
            let valid = action_maps.validate_custom_payload(*type_id, *schema_hash, bytes);
            if !valid {
                tracing::warn!(
                    "Rejected custom input payload for {}: type_id={} schema_hash={} size={} is not registered with a matching runtime schema",
                    event.control_path,
                    type_id,
                    schema_hash,
                    bytes.len()
                );
            }
            valid
        }
        _ => true,
    }
}

fn filter_valid_frame_input(action_maps: &ActionMapSet, frame_input: &mut FrameInput) {
    frame_input.actions.retain_mut(|state| {
        state.value = action_maps.normalize_action_value(std::mem::take(&mut state.value));
        let valid = if let Some(value_type) = action_maps.action_value_type(state.action_id) {
            action_maps.validate_action_value(value_type, &state.value)
        } else {
            match &state.value {
                ActionValue::Custom {
                    type_id,
                    schema_hash,
                    actuated: _,
                    actuation_amount: _,
                    bytes,
                } => {
                    action_maps.validate_custom_payload(*type_id, *schema_hash, bytes)
                }
                _ => true,
            }
        };
        if !valid {
            tracing::warn!(
                "Rejected injected input action value for action_id={}: custom payload does not match the runtime schema",
                state.action_id.0
            );
        }
        valid
    });
}
