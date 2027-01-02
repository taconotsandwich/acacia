use crate::accessibility::{AccessibilityConfig, AccessibilityState};
use crate::context::ContextStack;
use crate::hash::{HashMap, HashSet};
use crate::intent_log::IntentLog;
use crate::interaction::{Interaction, InteractionDescriptor};
use crate::mapping::{ActionMapSet, HeldButtons, MapResolution};
use crate::plugin::{ActionPhaseEvent, ControlSchemeChanged};
use crate::rebind::{InputBindingOverrides, InputRebindStatus, RebindState};
use crate::snapshot::FrameInput;
use crate::{ActionId, InputDeviceId, InputUser, InputValue, MapId};
use std::collections::VecDeque;

pub(crate) const SNAPSHOT_HISTORY_CAPACITY: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InputUserError {
    #[error("input user is invalid or has been removed")]
    InvalidUser,
    #[error("the primary input user cannot be removed")]
    PrimaryRemoval,
    #[error("input user indices are exhausted")]
    IndicesExhausted,
    #[error("input device is not connected")]
    DisconnectedDevice,
    #[error("control scheme is not declared by the project")]
    UndeclaredScheme,
}

#[derive(Default)]
pub(crate) struct UserScratch {
    pub effective_maps: Option<ActionMapSet>,
    pub active_maps_owned: Vec<String>,
    pub active_action_ids: Vec<ActionId>,
    pub active_maps: Vec<MapResolution>,
}

pub(crate) struct ProvidedAction {
    pub value: InputValue,
    pub devices: Vec<InputDeviceId>,
}

pub struct UserState {
    pub(crate) paired_devices: HashSet<InputDeviceId>,
    pub intent_log: IntentLog,
    pub context_stack: ContextStack,
    pub accessibility: AccessibilityState,
    pub rebind: RebindState,
    pub(crate) rebind_operations: crate::rebind::operations::RebindOperations,
    pub binding_overrides: InputBindingOverrides,
    pub prev_values: HashMap<ActionId, InputValue>,
    pub interaction_states: HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    pub(crate) held_buttons: HeldButtons,
    pub injected_frame: Option<FrameInput>,
    pub snapshot_history: VecDeque<FrameInput>,
    pub(crate) fixed_history: VecDeque<crate::fixed::FixedFrameRecord>,
    pub active_scheme: Option<String>,
    pub scheme_used: bool,
    /// The device the user pressed last, which says what the user plays
    /// with when no control scheme says it.
    pub(crate) last_pressed_device: Option<InputDeviceId>,
    pub pending_scheme_changes: Vec<ControlSchemeChanged>,
    pub pending_action_events: Vec<ActionPhaseEvent>,
    pub last_rebind_status: Option<InputRebindStatus>,
    /// The values action-mode providers wrote, by action.
    pub(crate) provider_actions: HashMap<ActionId, ProvidedAction>,
    /// The devices and active maps last reported to the providers.
    pub(crate) reported_maps: Option<(Vec<InputDeviceId>, Vec<MapId>)>,
    pub(crate) scratch: UserScratch,
}

impl UserState {
    pub(crate) fn new(capacity: usize, accessibility: AccessibilityConfig) -> Self {
        Self {
            paired_devices: HashSet::default(),
            intent_log: IntentLog::new(capacity),
            context_stack: ContextStack::new(),
            accessibility: AccessibilityState::new(accessibility),
            rebind: RebindState::new(),
            rebind_operations: crate::rebind::operations::RebindOperations::default(),
            binding_overrides: InputBindingOverrides::default(),
            prev_values: HashMap::default(),
            interaction_states: HashMap::default(),
            held_buttons: HeldButtons::default(),
            injected_frame: None,
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            fixed_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            active_scheme: None,
            scheme_used: false,
            last_pressed_device: None,
            pending_scheme_changes: Vec::new(),
            pending_action_events: Vec::new(),
            last_rebind_status: None,
            provider_actions: HashMap::default(),
            reported_maps: None,
            scratch: UserScratch::default(),
        }
    }

    pub fn paired_devices(&self) -> impl Iterator<Item = InputDeviceId> + '_ {
        let mut devices = self.paired_devices.iter().copied().collect::<Vec<_>>();
        devices.sort_by_key(|device| device.0);
        devices.into_iter()
    }

    pub fn inject_frame_input(&mut self, frame: FrameInput) {
        self.injected_frame = Some(frame);
    }

    pub(crate) fn push_snapshot(&mut self, snapshot: FrameInput) {
        if self.snapshot_history.len() >= SNAPSHOT_HISTORY_CAPACITY {
            self.snapshot_history.pop_front();
        }
        self.snapshot_history.push_back(snapshot);
    }

    pub(crate) fn reset_action_state(&mut self, capacity: usize, accessibility: AccessibilityConfig) {
        self.rebind_operations.finish(InputRebindStatus::Canceled);
        let mut fresh = Self::new(capacity, accessibility);
        fresh.intent_log.preserve_sequence_from(&self.intent_log);
        fresh.rebind_operations = std::mem::take(&mut self.rebind_operations);
        fresh.paired_devices = std::mem::take(&mut self.paired_devices);
        fresh.context_stack = std::mem::take(&mut self.context_stack);
        fresh.binding_overrides = std::mem::take(&mut self.binding_overrides);
        fresh.active_scheme = self.active_scheme.take();
        fresh.scheme_used = self.scheme_used;
        fresh.last_pressed_device = self.last_pressed_device;
        fresh.pending_scheme_changes = std::mem::take(&mut self.pending_scheme_changes);
        *self = fresh;
    }
}

pub(crate) struct UserRegistry {
    users: Vec<Option<UserState>>,
    primary_explicit: bool,
    ownership_epochs: HashMap<InputDeviceId, u64>,
    /// Devices a user let go of (unpair or user removal). Platform grouping
    /// skips them until they are paired again or reconnect.
    released: HashSet<InputDeviceId>,
    log_capacity: usize,
    accessibility_config: AccessibilityConfig,
}

impl UserRegistry {
    pub fn new(capacity: usize, accessibility: AccessibilityConfig) -> Self {
        Self {
            users: vec![Some(UserState::new(capacity, accessibility.clone()))],
            primary_explicit: false,
            ownership_epochs: HashMap::default(),
            released: HashSet::default(),
            log_capacity: capacity,
            accessibility_config: accessibility,
        }
    }

    pub(crate) fn end_play(&mut self) {
        let mut primary = self.users[0].take().expect("primary user always exists");
        let contexts = primary.context_stack.iter().map(|entry| entry.id).collect::<Vec<_>>();
        for context in contexts {
            primary.context_stack.pop(context);
        }
        primary.rebind_operations.clear();
        let mut fresh = UserState::new(self.log_capacity, self.accessibility_config.clone());
        fresh.context_stack = primary.context_stack;
        fresh.rebind_operations = primary.rebind_operations;
        for state in &mut self.users {
            *state = None;
        }
        self.users[0] = Some(fresh);
        self.primary_explicit = false;
        self.ownership_epochs.clear();
        self.released.clear();
    }

    pub fn primary(&self) -> InputUser {
        InputUser::from_index(0).expect("primary user index is representable")
    }

    pub fn get(&self, user: InputUser) -> Option<&UserState> {
        self.users.get(user.index()? as usize)?.as_ref()
    }

    pub fn get_mut(&mut self, user: InputUser) -> Option<&mut UserState> {
        self.users.get_mut(user.index()? as usize)?.as_mut()
    }

    pub fn iter(&self) -> impl Iterator<Item = (InputUser, &UserState)> {
        self.users.iter().enumerate().filter_map(|(index, state)| {
            state.as_ref().map(|state| {
                (
                    InputUser::from_index(index as u32).expect("allocated user index is representable"),
                    state,
                )
            })
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut UserState> {
        self.users.iter_mut().flatten()
    }

    pub fn update_config(&mut self, capacity: usize, accessibility: AccessibilityConfig) {
        self.log_capacity = capacity;
        self.accessibility_config = accessibility;
        for state in self.users.iter_mut().flatten() {
            state.reset_action_state(capacity, self.accessibility_config.clone());
        }
    }

    pub fn update_authored_accessibility(&mut self, accessibility: AccessibilityConfig) {
        self.accessibility_config = accessibility;
        for state in self.users.iter_mut().flatten() {
            state.accessibility.config = self.accessibility_config.clone();
        }
    }

    pub fn add(&mut self) -> Result<InputUser, InputUserError> {
        let index = i32::try_from(self.users.len()).map_err(|_| InputUserError::IndicesExhausted)? as u32;
        let user = InputUser::from_index(index).ok_or(InputUserError::IndicesExhausted)?;
        self.users.push(Some(UserState::new(
            self.log_capacity,
            self.accessibility_config.clone(),
        )));
        Ok(user)
    }

    pub fn remove(&mut self, user: InputUser) -> Result<UserState, InputUserError> {
        let index = user.index().ok_or(InputUserError::InvalidUser)?;
        if index == 0 {
            return Err(InputUserError::PrimaryRemoval);
        }
        let removed = self
            .users
            .get_mut(index as usize)
            .and_then(Option::take)
            .ok_or(InputUserError::InvalidUser)?;
        for device in &removed.paired_devices {
            self.bump_ownership(*device);
            self.released.insert(*device);
        }
        Ok(removed)
    }

    pub fn owner(&self, device: InputDeviceId) -> Option<InputUser> {
        self.iter()
            .find_map(|(user, state)| state.paired_devices.contains(&device).then_some(user))
    }

    pub fn eligible(&self, user: InputUser, device: InputDeviceId) -> bool {
        if self.get(user).is_none() {
            return false;
        }
        match self.owner(device) {
            Some(owner) => owner == user,
            None => user == self.primary() && !self.primary_explicit,
        }
    }

    pub fn pair(&mut self, user: InputUser, device: InputDeviceId) -> Result<(), InputUserError> {
        if self.get(user).is_none() {
            return Err(InputUserError::InvalidUser);
        }
        if self.owner(device) != Some(user) {
            self.bump_ownership(device);
        }
        for state in self.users.iter_mut().flatten() {
            state.paired_devices.remove(&device);
        }
        self.released.remove(&device);
        self.get_mut(user)
            .expect("user was validated")
            .paired_devices
            .insert(device);
        if user == self.primary() {
            self.primary_explicit = true;
        }
        Ok(())
    }

    pub fn unpair(&mut self, user: InputUser, device: InputDeviceId) -> Result<(), InputUserError> {
        if self
            .get_mut(user)
            .ok_or(InputUserError::InvalidUser)?
            .paired_devices
            .remove(&device)
        {
            self.bump_ownership(device);
            self.released.insert(device);
        }
        Ok(())
    }

    pub fn ownership_epoch(&self, device: InputDeviceId) -> u64 {
        self.ownership_epochs.get(&device).copied().unwrap_or_default()
    }

    pub fn is_released(&self, device: InputDeviceId) -> bool {
        self.released.contains(&device)
    }

    pub fn retain_connected(&mut self, connected: &HashSet<InputDeviceId>) {
        self.released.retain(|device| connected.contains(device));
        let mut removed = HashSet::default();
        for state in self.users.iter_mut().flatten() {
            state.paired_devices.retain(|device| {
                if connected.contains(device) {
                    return true;
                }
                removed.insert(*device);
                false
            });
        }
        for device in removed {
            self.bump_ownership(device);
        }
    }

    fn bump_ownership(&mut self, device: InputDeviceId) {
        let epoch = self.ownership_epochs.entry(device).or_default();
        *epoch = epoch.checked_add(1).expect("input ownership sequence exhausted");
    }
}
