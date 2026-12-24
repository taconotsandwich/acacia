use super::InputState;
use crate::provider::InputProvider;
use crate::users::{InputUserError, UserState};
use crate::{FrameInput, InputDeviceId, InputUser};

impl InputState {
    /// Clears play-owned users, pairings and overrides when play ends, not on reload.
    pub fn end_play(&mut self) {
        let devices = self
            .users
            .iter()
            .flat_map(|(_, state)| state.paired_devices())
            .collect::<Vec<_>>();
        for device in devices {
            self.providers.stop_haptics(device);
        }
        self.users.end_play();
        self.scheme_event_cursor = self.frame;
        self.engine_scheme_cursor = self.frame;
        self.published_device_frame = None;
        self.published_action_frame = None;
        self.fixed_readers.clear();
        self.playing_curves.clear();
        self.pending_rebind_finished.clear();
        self.pending_unpaired_device_uses.clear();
        self.pending_device_changes.clear();
        self.rebind_suppression = Default::default();
        self.gameplay_keys_blocked = false;
        self.text_input_claimed = false;
        self.clear_text_sessions();
        self.prev_ui_nav_direction = None;
    }

    pub fn primary_user(&self) -> InputUser {
        self.users.primary()
    }

    pub fn primary(&self) -> &UserState {
        self.users
            .get(self.primary_user())
            .expect("primary input user always exists")
    }

    pub fn primary_mut(&mut self) -> &mut UserState {
        let primary = self.primary_user();
        self.users.get_mut(primary).expect("primary input user always exists")
    }

    pub fn users(&self) -> impl Iterator<Item = InputUser> + '_ {
        self.users.iter().map(|(user, _)| user)
    }

    pub fn user_at(&self, index: u32) -> Option<InputUser> {
        InputUser::from_index(index).filter(|user| self.users.get(*user).is_some())
    }

    pub fn user(&self, user: InputUser) -> Result<&UserState, InputUserError> {
        self.users.get(user).ok_or(InputUserError::InvalidUser)
    }

    pub fn user_mut(&mut self, user: InputUser) -> Result<&mut UserState, InputUserError> {
        self.users.get_mut(user).ok_or(InputUserError::InvalidUser)
    }

    pub fn add_user(&mut self) -> Result<InputUser, InputUserError> {
        self.users.add()
    }

    pub fn remove_user(&mut self, user: InputUser) -> Result<(), InputUserError> {
        let mut removed = self.users.remove(user)?;
        removed
            .rebind_operations
            .finish(crate::rebind::InputRebindStatus::Canceled);
        self.pending_rebind_finished
            .append(&mut removed.rebind_operations.finished);
        self.end_rumble_curves(user);
        for device in removed.paired_devices() {
            self.providers.stop_haptics(device);
        }
        self.providers.active_maps_changed(user, &[], &[]);
        Ok(())
    }

    pub fn pair(&mut self, user: InputUser, device: InputDeviceId) -> Result<(), InputUserError> {
        self.user(user)?;
        if !self.providers.devices().iter().any(|info| info.id == device) {
            return Err(InputUserError::DisconnectedDevice);
        }
        if self.users.owner(device).is_some_and(|owner| owner != user) {
            self.providers.stop_haptics(device);
        }
        self.users.pair(user, device)?;
        self.pair_platform_user_devices();
        Ok(())
    }

    pub fn unpair(&mut self, user: InputUser, device: InputDeviceId) -> Result<(), InputUserError> {
        let owned = self.users.owner(device) == Some(user);
        self.users.unpair(user, device)?;
        if owned {
            self.providers.stop_haptics(device);
        }
        Ok(())
    }

    pub fn inject_frame_input(&mut self, user: InputUser, frame: FrameInput) -> Result<(), InputUserError> {
        self.user_mut(user)?.inject_frame_input(frame);
        Ok(())
    }

    pub fn set_scheme(&mut self, user: InputUser, name: &str) -> Result<(), InputUserError> {
        self.user(user)?;
        if !self.action_maps.schemes.iter().any(|scheme| scheme.name == name) {
            return Err(InputUserError::UndeclaredScheme);
        }
        let frame = self.frame;
        let state = self.user_mut(user)?;
        state.scheme_used = true;
        super::apply_detected_scheme(Some(name.to_owned()), user, state, frame);
        Ok(())
    }

    pub(super) fn refresh_user_schemes(&mut self) {
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            let devices = self.scheme_devices(handle);
            let state = self.users.get_mut(handle).expect("allocated user is valid");
            let (scheme, _) = super::detect_scheme(
                &[],
                &self.interner,
                &self.action_maps,
                &self.layouts,
                state.active_scheme.as_deref(),
                &devices,
                state.scheme_used,
            );
            super::apply_detected_scheme(scheme, handle, state, self.frame);
        }
    }

    /// Each device the user may use, with its layout.
    pub(super) fn scheme_devices(&self, handle: InputUser) -> Vec<(InputDeviceId, std::borrow::Cow<'static, str>)> {
        let mut devices = self
            .providers
            .devices()
            .iter()
            .filter(|device| self.users.eligible(handle, device.id))
            .map(|device| (device.id, device.layout.clone()))
            .collect::<Vec<_>>();
        for (id, layout) in self.physical.virtual_devices() {
            if self.users.eligible(handle, id) && !devices.iter().any(|(known, _)| *known == id) {
                devices.push((id, layout.into()));
            }
        }
        devices
    }
}

impl UserState {
    pub fn last_snapshot(&self) -> Option<&FrameInput> {
        self.snapshot_history.back()
    }
}
