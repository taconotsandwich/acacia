use super::InputResource;
use crate::rebind::parts;
use crate::rebind::{BindingError, InputBindingSlot, InputConflictPolicy};
use crate::InputUser;

impl InputResource {
    pub fn try_find_binding_conflict(
        &self,
        slot: &InputBindingSlot,
        path: &str,
    ) -> Result<Option<InputBindingSlot>, BindingError> {
        self.binding_default_path(slot)?;
        if path.trim().is_empty() {
            return Err(BindingError::EmptyPath);
        }
        for candidate in self.binding_slots(slot.user())? {
            if candidate == *slot
                || !(slot.scheme().is_empty()
                    || candidate.scheme().is_empty()
                    || candidate.scheme() == slot.scheme())
            {
                continue;
            }
            if self.binding_path(&candidate)? == path {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    }

    pub fn apply_rebind_candidate(
        &mut self,
        slot: &InputBindingSlot,
        path: &str,
        policy: InputConflictPolicy,
    ) -> Result<Option<InputBindingSlot>, BindingError> {
        let old_path = self.binding_path(slot)?.to_owned();
        let conflict = self.try_find_binding_conflict(slot, path)?;
        if let Some(other) = &conflict {
            match policy {
                InputConflictPolicy::Reject => return Err(BindingError::Conflict),
                InputConflictPolicy::Swap => self.override_binding(other, &old_path)?,
                InputConflictPolicy::Allow => {}
            }
        }
        self.override_binding(slot, path)?;
        Ok(if policy == InputConflictPolicy::Swap {
            conflict
        } else {
            None
        })
    }

    pub(crate) fn binding_slots(
        &self,
        user: InputUser,
    ) -> Result<Vec<InputBindingSlot>, BindingError> {
        self.user(user)?;
        let mut slots = Vec::new();
        for map in self.action_maps.maps.values() {
            for action in map.actions.values() {
                let mut indices = crate::hash::HashMap::<&str, u32>::default();
                for binding in map.bindings.get(&action.action_id).into_iter().flatten() {
                    let index = indices.entry(&binding.scheme).or_default();
                    for part in parts::parts(&binding.source) {
                        slots.push(self.binding_slot(
                            user,
                            action.action_id,
                            &binding.scheme,
                            *index,
                            *part,
                        )?);
                    }
                    *index += 1;
                }
            }
        }
        slots.sort_by(|left, right| {
            (
                left.action().0,
                left.scheme(),
                self.binding_index(left).unwrap_or_default(),
                left.part() as u8,
            )
                .cmp(&(
                    right.action().0,
                    right.scheme(),
                    self.binding_index(right).unwrap_or_default(),
                    right.part() as u8,
                ))
        });
        Ok(slots)
    }
}
