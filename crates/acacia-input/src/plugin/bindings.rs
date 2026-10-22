use super::InputResource;
use crate::rebind::parts;
use crate::rebind::slots::{find_binding, BindingSlotKey};
use crate::rebind::{BindingError, InputBindingSlot, InputCompositePart};
use crate::{ActionId, InputUser};

impl InputResource {
    pub fn binding_slot(
        &self,
        user: InputUser,
        action: ActionId,
        scheme: &str,
        index: u32,
        part: InputCompositePart,
    ) -> Result<InputBindingSlot, BindingError> {
        self.user(user)?;
        let key = BindingSlotKey::from_index(&self.action_maps, action, scheme, index, part)?;
        Ok(InputBindingSlot { user, key })
    }

    pub fn binding_is_valid(&self, slot: &InputBindingSlot) -> bool {
        self.binding_default_path(slot).is_ok()
    }

    pub fn binding_index(&self, slot: &InputBindingSlot) -> Result<u32, BindingError> {
        self.binding_default_path(slot)?;
        slot.key
            .index_in_scheme(&self.action_maps)
            .ok_or(BindingError::InvalidSlot)
    }

    pub fn binding_default_path(&self, slot: &InputBindingSlot) -> Result<&str, BindingError> {
        self.user(slot.user)?;
        let binding =
            find_binding(&self.action_maps, &slot.key).ok_or(BindingError::InvalidSlot)?;
        parts::path(&binding.source, slot.key.part).ok_or(BindingError::InvalidPart)
    }

    pub fn binding_path(&self, slot: &InputBindingSlot) -> Result<&str, BindingError> {
        let default = self.binding_default_path(slot)?;
        let state = self.user(slot.user)?;
        Ok(state
            .binding_overrides
            .get(&slot.key)
            .filter(|entry| self.action_key(slot.key.action) == Some(entry.action_key.as_str()))
            .map_or(default, |entry| entry.path.as_str()))
    }

    pub fn binding_is_overridden(&self, slot: &InputBindingSlot) -> Result<bool, BindingError> {
        self.binding_default_path(slot)?;
        Ok(self
            .user(slot.user)?
            .binding_overrides
            .get(&slot.key)
            .is_some_and(|entry| {
                self.action_key(slot.key.action) == Some(entry.action_key.as_str())
            }))
    }

    pub fn override_binding(
        &mut self,
        slot: &InputBindingSlot,
        path: &str,
    ) -> Result<(), BindingError> {
        self.binding_default_path(slot)?;
        if path.trim().is_empty() {
            return Err(BindingError::EmptyPath);
        }
        let action_key = self
            .action_key(slot.key.action)
            .ok_or(BindingError::InvalidSlot)?
            .to_owned();
        self.user_mut(slot.user)?.binding_overrides.insert(
            slot.key.clone(),
            action_key,
            path.to_owned(),
        );
        Ok(())
    }

    pub fn reset_binding(&mut self, slot: &InputBindingSlot) -> Result<(), BindingError> {
        self.binding_default_path(slot)?;
        let _ = self
            .user_mut(slot.user)?
            .binding_overrides
            .remove(&slot.key);
        Ok(())
    }

    pub fn reset_all_bindings(&mut self, user: InputUser) -> Result<(), BindingError> {
        self.user_mut(user)?.binding_overrides.clear();
        Ok(())
    }

    pub(crate) fn action_key(&self, action: ActionId) -> Option<&str> {
        self.action_maps
            .maps
            .values()
            .flat_map(|map| map.actions.values())
            .find(|definition| definition.action_id == action)
            .map(|definition| definition.key.as_str())
    }
}
