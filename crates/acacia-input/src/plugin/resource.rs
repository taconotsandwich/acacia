#[cfg(feature = "action-maps")]
use super::resolution::{complete_user_frame, prepare_user_frame, resolve_user_sample};
use super::validation::*;
use super::*;
#[cfg(feature = "action-maps")]
use crate::mapping::candidates::DeviceView;

impl InputResource {
    pub fn poll_tick(&mut self, delta: f64) -> Result<(), InputPollError> {
        #[cfg(feature = "action-maps")]
        for (_, user) in self.users.iter() {
            if let Some(frame) = &user.injected_frame {
                validate_frame_input(&self.action_maps, frame)?;
            }
        }
        self.scratch.events.clear();
        self.scratch.text_events.clear();
        self.providers
            .poll(&mut self.scratch.events, &mut self.scratch.text_events);
        self.rejected_events.clear();
        #[cfg(feature = "action-maps")]
        let action_maps = &self.action_maps;
        let rejected = &mut self.rejected_events;
        self.scratch.events.retain(|event| {
            #[cfg(feature = "action-maps")]
            let checked = validate_raw_event_value(action_maps, event);
            #[cfg(not(feature = "action-maps"))]
            let checked = validate_raw_event_finite(event);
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
            if event.control_path.starts_with("TextInput/")
                || self.physical.get(event.device_id).is_some()
            {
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
            if event.control_path.starts_with("TextInput/") {
                process_raw_event(event, &mut self.raw_state, &mut self.interner);
            } else {
                #[cfg(feature = "action-maps")]
                self.record_unpaired_press(event);
                #[cfg(feature = "action-maps")]
                self.rearm_rebind_suppression(event);
                #[cfg(feature = "action-maps")]
                self.process_rebind_event(event);
                self.physical.process(event, &mut self.interner);
                self.physical.aggregate(&mut self.raw_state, &self.interner);
            }
            #[cfg(feature = "action-maps")]
            self.resolve_users(delta, true);
            #[cfg(feature = "action-maps")]
            self.release_rebind_suppression(event);
        }
        self.scratch.events = events;
        #[cfg(feature = "action-maps")]
        self.finish_users(delta);
        Ok(())
    }

    fn advance_frame(&mut self, delta: f64) {
        #[cfg(feature = "action-maps")]
        self.pending_unpaired_device_uses.clear();
        self.frame += 1;
        self.time += delta;
        self.frame_delta = delta;
    }

    fn refresh_devices(&mut self) {
        self.pending_device_connected.clear();
        self.pending_device_disconnected.clear();
        self.scratch.current_device_ids.clear();
        for device in self.providers.devices() {
            self.scratch.current_device_ids.insert(device.id);
            if !self.known_device_ids.contains(&device.id) {
                self.pending_device_connected.push(DeviceConnectedEvent {
                    device_type: device.device_type.to_owned(),
                    device_name: device.name.clone(),
                });
            self.raw_state.disconnect_gamepad(*device_id);
            false
        });
        for device in self.providers.devices() {
            if self.known_devices.contains_key(&device.id) {
                continue;
            }
        }
        for old in &self.known_device_ids {
            if !self.scratch.current_device_ids.contains(old) {
                self.pending_device_disconnected
                    .push(DeviceDisconnectedEvent {
                        device_type: "Unknown".into(),
                        device_name: String::new(),
                    });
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
        self.physical.sync(self.providers.devices());
        self.physical.aggregate(&mut self.raw_state, &self.interner);
        #[cfg(feature = "action-maps")]
        {
            self.users
                .retain_connected(&self.scratch.current_device_ids);
            self.pair_platform_user_devices();
            self.rebind_suppression
                .consumed
                .retain(|(id, _), _| self.physical.get(*id).is_some());
            self.rebind_suppression.refresh_masks();
        }
        std::mem::swap(
            &mut self.known_device_ids,
            &mut self.scratch.current_device_ids,
        );
    }

    #[cfg(feature = "action-maps")]
    fn prepare_users(&mut self) {
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            let events = self
                .scratch
                .events
                .iter()
                .filter(|event| self.users.eligible(handle, event.device_id))
                .cloned()
                .collect::<Vec<_>>();
            let devices = self.scheme_devices(handle);
            let state = self.users.get_mut(handle).expect("allocated user is valid");
            prepare_user_frame(
                handle,
                state,
                &self.action_maps,
                &devices,
                &events,
                self.time,
                self.frame,
            );
        }
    }

    #[cfg(feature = "action-maps")]
    fn resolve_users(&mut self, delta: f64, transitions_only: bool) {
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            let devices = self
                .physical
                .iter()
                .filter(|(id, _)| self.users.eligible(handle, *id))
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
        self.pending_device_connected.clear();
        self.pending_device_disconnected.clear();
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
