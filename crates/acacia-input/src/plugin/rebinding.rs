use super::InputResource;
use crate::mapping::ActionMapSet;
use crate::provider::RawInputEvent;
use crate::rebind::operations::{InputRebind, InputRebindOptions, RebindOperation};
use crate::rebind::{
    BindingError, InputBindingSlot, InputCompositePart, RebindRequest, RebindStatus,
};
use crate::types::{ActionValueType, ControlBindingKind};
use crate::{ActionValue, InputUser};

impl InputResource {
    pub fn start_rebind(
        &mut self,
        slot: &InputBindingSlot,
        options: InputRebindOptions,
    ) -> Result<InputRebind, BindingError> {
        self.binding_default_path(slot)?;
        let expected_type = if slot.part() != InputCompositePart::None {
            ControlBindingKind::Button
        } else {
            match self.action_maps.action_value_type(slot.action()) {
                Some(ActionValueType::Button) => ControlBindingKind::Button,
                Some(ActionValueType::Axis) => ControlBindingKind::Axis,
                Some(ActionValueType::Vector2) => ControlBindingKind::Vector2,
                _ => ControlBindingKind::None,
            }
        };
        let time = self.time;
        let state = self.user_mut(slot.user())?;
        let handle = state
            .rebind_operations
            .begin(slot.clone(), options.conflicts);
        state.rebind.start(
            RebindRequest {
                action_id: slot.action(),
                expected_type,
                cancel_path: options.cancel_with,
                timeout_secs: options.timeout.as_secs_f64(),
            },
            time,
        );
        state.last_rebind_status = Some(RebindStatus::Listening);
        Ok(handle)
    }

    pub fn rebind_status(&self, handle: InputRebind) -> Option<&RebindStatus> {
        self.rebind_operation(handle)
            .map(|operation| &operation.status)
    }

    pub fn rebind_candidate(&self, handle: InputRebind) -> Option<&str> {
        match self.rebind_status(handle)? {
            RebindStatus::Completed { path } | RebindStatus::Rejected { path } => Some(path),
            _ => None,
        }
    }

    pub fn rebind_swapped_with(&self, handle: InputRebind) -> Option<&InputBindingSlot> {
        self.rebind_operation(handle)?.swapped_with.as_ref()
    }

    pub fn rebind_slot(&self, handle: InputRebind) -> Option<&InputBindingSlot> {
        self.rebind_operation(handle)
            .map(|operation| &operation.slot)
    }

    pub fn cancel_rebind(&mut self, handle: InputRebind) -> bool {
        let Ok(state) = self.user_mut(handle.user) else {
            return false;
        };
        if state.rebind_operations.active != Some(handle.id) {
            return false;
        }
        state.rebind.cancel();
        state.rebind_operations.finish(RebindStatus::Canceled);
        state.last_rebind_status = Some(RebindStatus::Canceled);
        true
    }

    fn rebind_operation(&self, handle: InputRebind) -> Option<&RebindOperation> {
        self.user(handle.user)
            .ok()?
            .rebind_operations
            .records
            .get(&handle.id)
    }

    pub(super) fn advance_rebinds(&mut self) {
        for state in self.users.iter_mut() {
            if state.injected_frame.is_none() && state.rebind_operations.active.is_some() {
                let status = state.rebind.poll(&[], &self.interner, self.time);
                state.rebind_operations.finish(status.clone());
                state.last_rebind_status = Some(status);
            }
        }
    }

    pub(super) fn process_rebind_event(&mut self, event: &RawInputEvent) {
        let handles = self.users().collect::<Vec<_>>();
        for handle in handles {
            if !self.users.eligible(handle, event.device_id) {
                continue;
            }
            let slot = self.users.get(handle).and_then(|state| {
                if state.injected_frame.is_some() {
                    return None;
                }
                let id = state.rebind_operations.active?;
                state
                    .rebind_operations
                    .records
                    .get(&id)
                    .map(|operation| operation.slot.clone())
            });
            let Some(slot) = slot else {
                continue;
            };
            if !self.rebind_device_matches(handle, &slot, event) {
                continue;
            }
            let mut candidates = vec![event.clone()];
            if let Some(device) = self.physical.get(event.device_id) {
                if slot.part() == InputCompositePart::None
                    && self.action_maps.action_value_type(slot.action())
                        == Some(&ActionValueType::Vector2)
                {
                    if let Some(candidate) = crate::rebind::controls::stick_candidate(
                        event,
                        &device.raw,
                        &mut self.interner,
                    ) {
                        candidates.push(candidate);
                    }
                }
                let interner = &self.interner;
                candidates.retain(|candidate| {
                    let path = interner.resolve(candidate.control.0).unwrap_or_default();
                    let previous = crate::rebind::controls::read_stick(
                        path,
                        candidate.device_id,
                        &device.raw,
                        interner,
                    )
                    .map(ActionValue::Vector2)
                    .unwrap_or_else(|| {
                        crate::mapping::resolve_control_value(path, &device.raw, interner)
                    });
                    !candidate_actuated(&previous)
                });
            }
            let (mut status, consumed, policy) = {
                let state = self.users.get_mut(handle).expect("allocated user is valid");
                let id = state
                    .rebind_operations
                    .active
                    .expect("active operation was validated");
                let policy = state.rebind_operations.records[&id].conflicts;
                let status = state.rebind.poll(&candidates, &self.interner, self.time);
                (status, state.rebind.take_consumed(), policy)
            };
            if let Some((device, path)) = consumed {
                self.rebind_suppression.suppress(device, path);
            }
            let mut swapped_with = None;
            if let RebindStatus::Completed { path } = &status {
                match self.apply_rebind_candidate(&slot, path, policy) {
                    Ok(swapped) => swapped_with = swapped,
                    Err(BindingError::Conflict) => {
                        status = RebindStatus::Rejected { path: path.clone() }
                    }
                    Err(_) => status = RebindStatus::Canceled,
                }
            }
            let state = self.users.get_mut(handle).expect("allocated user is valid");
            if matches!(status, RebindStatus::Completed { .. }) {
                refresh_effective_maps(state, &self.action_maps);
            }
            if let Some(id) = state.rebind_operations.active {
                state
                    .rebind_operations
                    .records
                    .get_mut(&id)
                    .expect("active record exists")
                    .swapped_with = swapped_with;
            }
            state.last_rebind_status = Some(status.clone());
            state.rebind_operations.finish(status);
        }
    }

    fn rebind_device_matches(
        &self,
        handle: InputUser,
        slot: &InputBindingSlot,
        event: &RawInputEvent,
    ) -> bool {
        if slot.scheme().is_empty() {
            return true;
        }
        let Some(scheme) = self
            .action_maps
            .schemes
            .iter()
            .find(|scheme| scheme.name == slot.scheme())
        else {
            return false;
        };
        self.scheme_devices(handle)
            .iter()
            .find(|(id, _)| *id == event.device_id)
            .is_some_and(|(_, device_layout)| {
                scheme.requires.iter().any(|layout| layout == device_layout)
            })
    }

    pub(super) fn release_rebind_suppression(&mut self, event: &RawInputEvent) {
        let Some(device) = self.physical.get(event.device_id) else {
            return;
        };
        for ((id, path), released) in &mut self.rebind_suppression.consumed {
            if *id == event.device_id {
                if let Some(value) = crate::rebind::controls::candidate_for_path(
                    path,
                    event,
                    &device.raw,
                    &self.interner,
                ) {
                    if !candidate_actuated(&value) {
                        *released = true;
                    }
                }
            }
        }
    }

    pub(super) fn rearm_rebind_suppression(&mut self, event: &RawInputEvent) {
        let Some(device) = self.physical.get(event.device_id) else {
            return;
        };
        self.rebind_suppression
            .consumed
            .retain(|(id, path), released| {
                !(*id == event.device_id
                    && *released
                    && crate::rebind::controls::candidate_for_path(
                        path,
                        event,
                        &device.raw,
                        &self.interner,
                    )
                    .is_some_and(|value| candidate_actuated(&value)))
            });
        self.rebind_suppression.refresh_masks();
    }
}

fn candidate_actuated(value: &ActionValue) -> bool {
    match value {
        ActionValue::Bool(value) => *value,
        ActionValue::Axis(value) => value.abs() > 0.5,
        ActionValue::Vector2([x, y]) => x.hypot(*y) > 0.5,
        _ => false,
    }
}

fn refresh_effective_maps(state: &mut crate::users::UserState, maps: &ActionMapSet) {
    state.scratch.effective_maps = state.binding_overrides.effective(maps);
    let maps = state.scratch.effective_maps.as_ref().unwrap_or(maps);
    state.scratch.active_maps =
        crate::mapping::context_maps(maps, &state.context_stack, state.active_scheme.as_deref());
}
