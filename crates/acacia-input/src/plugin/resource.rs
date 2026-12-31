#[cfg(feature = "action-maps")]
use super::resolution::{complete_user_frame, prepare_user_frame, resolve_user_sample};
use super::validation::*;
use super::*;
use crate::device::{InputDevice, InputDeviceChange, InputDeviceChangeKind};
#[cfg(feature = "action-maps")]
use crate::mapping::candidates::DeviceView;

impl InputState {
    pub fn poll_tick(&mut self, delta: f64) -> Result<(), InputPollError> {
        #[cfg(feature = "action-maps")]
        for (_, user) in self.users.iter() {
            if let Some(frame) = &user.injected_frame {
                validate_frame_input(&self.action_maps, frame)?;
            }
        }
        self.scratch.events.clear();
        self.scratch.text_events.clear();
        self.providers.poll(
            &mut self.scratch.events,
            &mut self.scratch.text_events,
            &mut self.interner,
        );
        self.maybe_warn_motion_sensors_unavailable();
        #[cfg(feature = "action-maps")]
        self.providers.poll_actions(&mut self.scratch.provider_actions);
        self.rejected_events.clear();
        #[cfg(feature = "action-maps")]
        let action_maps = &self.action_maps;
        let rejected = &mut self.rejected_events;
        let interner = &self.interner;
        self.scratch.events.retain(|event| {
            #[cfg(feature = "action-maps")]
            let checked = validate_raw_event_value(action_maps, event, interner);
            #[cfg(not(feature = "action-maps"))]
            let checked = validate_raw_event_finite(event, interner);
            match checked {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "Skipped malformed input event");
                    rejected.push(error);
                    false
                }
            }
        });
        self.advance_frame(delta);
        self.raw_state.begin_frame();
        self.physical.begin_frame();
        for event in self.scratch.text_events.drain(..) {
            self.raw_state.keyboard.push_text_event(event);
        }
        self.refresh_devices();
        #[cfg(feature = "action-maps")]
        {
            for event in &mut self.scratch.events {
                event.value = self
                    .action_maps
                    .normalize_action_value(std::mem::take(&mut event.value));
            }
            self.simulate_mouse_touch();
        }
        self.scratch.events.retain(|event| {
            if self.physical.get(event.device_id).is_some() {
                true
            } else {
                tracing::warn!("Skipped event from an unregistered input device");
                false
            }
        });
        #[cfg(feature = "action-maps")]
        {
            self.prepare_users();
            self.advance_rebinds();
        }
        let events = std::mem::take(&mut self.scratch.events);
        for event in &events {
            #[cfg(feature = "action-maps")]
            self.record_unpaired_press(event);
            #[cfg(feature = "action-maps")]
            self.rearm_rebind_suppression(event);
            #[cfg(feature = "action-maps")]
            self.process_rebind_event(event);
            self.physical.process(event, &self.interner);
            self.physical.aggregate(&mut self.raw_state, &self.interner);
            #[cfg(feature = "action-maps")]
            self.resolve_users(delta, true);
            #[cfg(feature = "action-maps")]
            self.release_rebind_suppression(event);
        }
        self.scratch.events = events;
        self.read_text_keys();
        #[cfg(feature = "action-maps")]
        {
            self.finish_users(delta);
            self.play_rumble_curves(delta);
        }
        Ok(())
    }

    fn advance_frame(&mut self, delta: f64) {
        #[cfg(feature = "action-maps")]
        {
            self.pending_unpaired_device_uses.clear();
            self.rebind_suppression.begin_poll();
        }
        self.frame += 1;
        self.time += delta;
        self.frame_delta = delta;
    }

    fn refresh_devices(&mut self) {
        self.pending_device_changes.clear();
        let devices = self.providers.devices();
        self.known_devices.retain(|device_id, known| {
            if devices.iter().any(|device| device.id == *device_id) {
                return true;
            }
            self.pending_device_changes.push(InputDeviceChange {
                device: InputDevice::new(
                    &self.layouts,
                    *device_id,
                    &known.layout,
                    &known.name,
                    known.platform_user,
                ),
                kind: InputDeviceChangeKind::Disconnected,
            });
            false
        });
        self.physical.sync(devices, &self.layouts);
        for device in devices {
            if let Some(known) = self.known_devices.get_mut(&device.id) {
                known.name.clone_from(&device.name);
                known.platform_user = device.platform_user;
                #[cfg(feature = "action-maps")]
                self.physical
                    .refresh_usages(device.id, &self.layouts, &device.layout, |usage| {
                        self.providers.usage_control(device.id, usage)
                    });
                continue;
            }
            #[cfg(feature = "action-maps")]
            self.physical.set_usages(
                device.id,
                crate::devices::usage_controls(&self.layouts, &device.layout, |usage| {
                    self.providers.usage_control(device.id, usage)
                }),
            );
            if self.layouts.is(&device.layout, "Gamepad") {
                self.physical
                    .connect_gamepad(device.id, device.name.clone(), self.providers.gamepad_model(device.id));
            }
            self.pending_device_changes.push(InputDeviceChange {
                device: InputDevice::of(&self.layouts, device),
                kind: InputDeviceChangeKind::Connected,
            });
            self.known_devices.insert(
                device.id,
                KnownDevice {
                    layout: device.layout.clone(),
                    name: device.name.clone(),
                    platform_user: device.platform_user,
                    resolution: self.providers.resolution(device.id),
                },
            );
        }
        self.physical.aggregate(&mut self.raw_state, &self.interner);
        #[cfg(feature = "action-maps")]
        {
            self.scratch.current_device_ids.clear();
            self.scratch
                .current_device_ids
                .extend(devices.iter().map(|device| device.id));
            self.users.retain_connected(&self.scratch.current_device_ids);
            self.pair_platform_user_devices();
            self.rebind_suppression
                .consumed
                .retain(|(id, _), _| self.physical.get(*id).is_some());
            self.rebind_suppression.refresh_masks();
        }
    }

    #[cfg(feature = "action-maps")]
    fn prepare_users(&mut self) {
        self.apply_provider_actions();
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            // A device in action mode picks no scheme: no binding reads it.
            let events = self
                .scratch
                .events
                .iter()
                .filter(|event| self.users.eligible(handle, event.device_id) && self.binds(event.device_id))
                .cloned()
                .collect::<Vec<_>>();
            let mut devices = self.scheme_devices(handle);
            devices.retain(|(id, _)| self.binds(*id));
            let state = self.users.get_mut(handle).expect("allocated user is valid");
            prepare_user_frame(
                handle,
                state,
                &self.action_maps,
                &self.layouts,
                &devices,
                &events,
                &self.interner,
                self.time,
                self.frame,
            );
        }
        self.report_active_maps();
    }

    /// Make the keyboard drive no action, or drive them again. While blocked,
    /// every keyboard-bound action reads as released from the next poll on,
    /// as if no keyboard were connected, but the keyboard itself still reads:
    /// its keys, its text and its composition. A text session blocks it so
    /// typing into a chat box does not also move the player.
    #[cfg(feature = "action-maps")]
    pub fn set_gameplay_keys_blocked(&mut self, blocked: bool) {
        self.gameplay_keys_blocked = blocked;
        self.sync_script_text_context();
    }

    /// Whether the keyboard drives no action; see [`Self::set_gameplay_keys_blocked`].
    #[cfg(feature = "action-maps")]
    pub fn gameplay_keys_blocked(&self) -> bool {
        self.gameplay_keys_blocked
    }

    /// Say whether a text session holds the game's text input. A built game's
    /// window gives gameplay no committed text while its text input is off,
    /// so committed text injected by the editor or a test host is dropped
    /// unless this is set.
    pub fn set_text_input_claimed(&mut self, claimed: bool) {
        self.text_input_claimed = claimed;
        #[cfg(feature = "action-maps")]
        self.sync_script_text_context();
    }

    /// Whether a text session holds the game's text input; see
    /// [`Self::set_text_input_claimed`].
    pub fn text_input_claimed(&self) -> bool {
        self.text_input_claimed
    }

    #[cfg(feature = "action-maps")]
    pub(crate) fn any_text_input_claimed(&self) -> bool {
        self.text_input_claimed || self.primary().context_stack.any_text_input_claimed()
    }

    #[cfg(feature = "action-maps")]
    pub(crate) fn raw_keyboard_has_primary_modifier(&self) -> bool {
        [
            "Keyboard/ControlLeft",
            "Keyboard/ControlRight",
            "Keyboard/MetaLeft",
            "Keyboard/MetaRight",
        ]
        .iter()
        .any(|path| {
            self.interner
                .lookup(path)
                .is_some_and(|id| self.raw_state.keyboard.is_held(crate::ControlId(id)))
        })
    }

    #[cfg(feature = "action-maps")]
    fn sync_script_text_context(&mut self) {
        use crate::context::{ContextPolicy, InputBlocking, InputContextDescriptor, SystemContextRole};
        let blocks = self.gameplay_keys_blocked;
        let text_input = self.text_input_claimed;
        if blocks || text_input {
            let _ = self.primary_mut().context_stack.upsert_system(
                SystemContextRole::ScriptTextInput,
                InputContextDescriptor {
                    name: "script.text_input".to_owned(),
                    priority: 190,
                    map: "__script.text_input".to_owned(),
                    blocking: InputBlocking::None,
                },
                ContextPolicy {
                    blocks_keyboard: blocks,
                    text_input,
                    ..Default::default()
                },
            );
        } else {
            let _ = self
                .primary_mut()
                .context_stack
                .remove_system(&SystemContextRole::ScriptTextInput);
        }
    }

    #[cfg(feature = "action-maps")]
    fn resolve_users(&mut self, delta: f64, transitions_only: bool) {
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            let devices = self
                .physical
                .iter()
                .filter(|(id, _)| self.users.eligible(handle, *id) && self.binds(*id))
                .map(|(id, state)| DeviceView {
                    key: crate::devices::SourceDevice {
                        id,
                        connection: state.connection,
                        ownership: self.users.ownership_epoch(id),
                    },
                    state,
                    suppressed: self.rebind_suppression.masks.get(&id),
                })
                .collect::<Vec<_>>();
            let state = self.users.get_mut(handle).expect("allocated user is valid");
            state.intent_log.set_sample_order(
                self.physical
                    .event_sequence()
                    .saturating_add(u64::from(!transitions_only)),
            );
            resolve_user_sample(
                state,
                &self.action_maps,
                &self.raw_state,
                &devices,
                &self.interner,
                self.time,
                self.frame,
                delta,
                transitions_only,
            );
        }
    }

    #[cfg(feature = "action-maps")]
    fn finish_users(&mut self, delta: f64) {
        self.resolve_users(delta, false);
        for state in self.users.iter_mut() {
            complete_user_frame(state, &self.action_maps, self.time, self.frame);
        }
    }

    #[cfg(feature = "action-maps")]
    pub fn resolve_current_raw_state(&mut self, delta: f64) {
        self.advance_frame(delta);
        self.pending_device_changes.clear();
        for state in self.users.iter_mut() {
            if let Some(frame) = &mut state.injected_frame {
                filter_valid_frame_input(&self.action_maps, frame);
            }
        }
        self.scratch.events.clear();
        self.prepare_users();
        self.finish_users(delta);
    }
}
