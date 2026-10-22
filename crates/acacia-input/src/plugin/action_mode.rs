use super::validation::validate_provider_action;
use super::InputResource;
use crate::provider::{InputProvider, InputResolution};
use crate::users::InputUserError;
use crate::{DeviceId, InputUser};

impl InputResource {
    /// Opens the binding panel of a provider that one of the user's devices
    /// comes from, such as Steam Input's. False when no provider has one.
    pub fn open_binding_panel(&mut self, user: InputUser) -> Result<bool, InputUserError> {
        if self.users.get(user).is_none() {
            return Err(InputUserError::InvalidUser);
        }
        let devices = self.user_device_ids(user);
        Ok(self.providers.open_binding_panel(user, &devices))
    }

    /// Whether bindings read the device: false for a device whose provider
    /// resolves its actions itself.
    pub(super) fn binds(&self, device: DeviceId) -> bool {
        self.known_devices
            .get(&device)
            .is_none_or(|known| known.resolution == InputResolution::Bindings)
    }

    /// Each connected device the user may use, in the providers' order.
    fn user_device_ids(&self, user: InputUser) -> Vec<DeviceId> {
        self.providers
            .devices()
            .iter()
            .filter(|device| self.users.eligible(user, device.id))
            .map(|device| device.id)
            .collect()
    }

    /// Keeps the action values the providers wrote this poll. A user takes
    /// them only while it may use a device in action mode, so a user that
    /// lets go of its last one drops them.
    pub(super) fn apply_provider_actions(&mut self) {
        for event in self.scratch.provider_actions.drain(..) {
            if let Err(error) = validate_provider_action(&self.action_maps, &event) {
                tracing::warn!(%error, "Skipped a malformed provider action");
                self.rejected_events.push(error);
                continue;
            }
            if self.action_maps.action_value_type(event.action).is_none() {
                tracing::warn!(
                    action = event.action.0,
                    "Skipped a provider action no map has"
                );
                continue;
            }
            if let Some(state) = self.users.get_mut(event.user) {
                let value = self.action_maps.normalize_action_value(event.value);
                state.provider_actions.insert(event.action, value);
            }
        }
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            let takes_actions = self.known_devices.iter().any(|(id, known)| {
                known.resolution == InputResolution::Actions && self.users.eligible(handle, *id)
            });
            if !takes_actions {
                let state = self.users.get_mut(handle).expect("allocated user is valid");
                state.provider_actions.clear();
            }
        }
    }

    /// Tells the providers each user whose active maps or devices changed
    /// since the last report.
    pub(super) fn report_active_maps(&mut self) {
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            let devices = self.user_device_ids(handle);
            let state = self.users.get_mut(handle).expect("allocated user is valid");
            let maps = state
                .scratch
                .active_maps
                .iter()
                .filter_map(|map| self.action_maps.map_id(&map.name))
                .collect::<Vec<_>>();
            if state
                .reported_maps
                .as_ref()
                .is_some_and(|(reported_devices, reported_maps)| {
                    *reported_devices == devices && *reported_maps == maps
                })
            {
                continue;
            }
            self.providers.active_maps_changed(handle, &devices, &maps);
            state.reported_maps = Some((devices, maps));
        }
    }
}
