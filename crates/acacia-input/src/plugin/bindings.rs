use super::InputState;
use crate::rebind::parts;
use crate::rebind::slots::{BindingIdentity, BindingSlotKey, bindings_for_action, find_binding};
use crate::rebind::{BindingError, InputBindingSlot, InputCompositePart, InputProcessorOverrides};
use crate::{ActionId, InputUser};

impl InputState {
    pub fn binding_count(&self, user: InputUser, action: ActionId, scheme: &str) -> Result<usize, BindingError> {
        self.user(user)?;
        Ok(bindings_for_action(&self.action_maps, action)
            .ok_or(BindingError::InvalidSlot)?
            .iter()
            .filter(|binding| binding.scheme == scheme)
            .count())
    }

    pub fn binding_slot_by_id(
        &self,
        user: InputUser,
        action: ActionId,
        scheme: &str,
        id: &str,
        part: InputCompositePart,
    ) -> Result<InputBindingSlot, BindingError> {
        let slot = InputBindingSlot {
            user,
            key: BindingSlotKey {
                action,
                scheme: scheme.to_owned(),
                binding: BindingIdentity::Id(id.to_owned()),
                part,
            },
        };
        self.binding_default_path(&slot)?;
        Ok(slot)
    }

    pub fn binding_usage(&self, slot: &InputBindingSlot) -> Result<Option<&str>, BindingError> {
        self.binding_default_path(slot)?;
        Ok(
            match &find_binding(&self.action_maps, &slot.key)
                .ok_or(BindingError::InvalidSlot)?
                .source
            {
                crate::mapping::BindingSource::Usage { usage } => Some(usage),
                _ => None,
            },
        )
    }

    fn binding_devices(&self, slot: &InputBindingSlot) -> Vec<(crate::InputDeviceId, std::borrow::Cow<'static, str>)> {
        let mut devices = self.scheme_devices(slot.user());
        devices.retain(|(id, layout)| {
            self.binds(*id)
                && (slot.scheme().is_empty()
                    || self
                        .action_maps
                        .schemes
                        .iter()
                        .find(|scheme| scheme.name == slot.scheme())
                        .is_some_and(|scheme| scheme.takes(&self.layouts, layout)))
        });
        devices.sort_by_key(|(id, _)| id.0);
        devices
    }

    pub fn binding_device(&self, slot: &InputBindingSlot) -> Result<Option<crate::InputDeviceId>, BindingError> {
        let path = self.binding_path(slot)?;
        let Some((layout, _)) = path.split_once('/') else {
            return Ok(None);
        };
        Ok(self
            .binding_devices(slot)
            .into_iter()
            .find(|(_, actual)| self.layouts.is(actual, layout))
            .map(|(id, _)| id))
    }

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
        let binding = find_binding(&self.action_maps, &slot.key).ok_or(BindingError::InvalidSlot)?;
        parts::path(&binding.source, slot.key.part).ok_or(BindingError::InvalidPart)
    }

    pub fn binding_path(&self, slot: &InputBindingSlot) -> Result<&str, BindingError> {
        let authored = self.binding_default_path(slot)?;
        let default = if let Some(usage) = self.binding_usage(slot)? {
            self.binding_devices(slot)
                .into_iter()
                .find_map(|(id, _)| self.physical.get(id)?.usages.get(usage).map(String::as_str))
                .unwrap_or("")
        } else {
            authored
        };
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
            .is_some_and(|entry| self.action_key(slot.key.action) == Some(entry.action_key.as_str())))
    }

    pub fn override_binding(&mut self, slot: &InputBindingSlot, path: &str) -> Result<(), BindingError> {
        self.binding_default_path(slot)?;
        if path.trim().is_empty() {
            return Err(BindingError::EmptyPath);
        }
        if self.any_text_input_claimed() && self.is_reserved_text_edit_override(slot, path) {
            return Err(BindingError::ReservedForTextEditing { path: path.to_owned() });
        }
        let action_key = self
            .action_key(slot.key.action)
            .ok_or(BindingError::InvalidSlot)?
            .to_owned();
        self.user_mut(slot.user)?
            .binding_overrides
            .insert(slot.key.clone(), action_key, path.to_owned());
        Ok(())
    }

    pub fn reset_binding(&mut self, slot: &InputBindingSlot) -> Result<(), BindingError> {
        self.binding_default_path(slot)?;
        let _ = self.user_mut(slot.user)?.binding_overrides.remove(&slot.key);
        Ok(())
    }

    pub fn reset_all_bindings(&mut self, user: InputUser) -> Result<(), BindingError> {
        self.user_mut(user)?.binding_overrides.clear();
        Ok(())
    }

    /// The processor overrides `user` holds for `action`, or the defaults.
    pub fn processor_overrides(
        &self,
        user: InputUser,
        action: ActionId,
    ) -> Result<InputProcessorOverrides, BindingError> {
        let state = self.user(user)?;
        let key = self.action_key(action).ok_or(BindingError::UnknownAction)?;
        Ok(state
            .binding_overrides
            .processors(action)
            .filter(|entry| entry.action_key == key)
            .map_or_else(InputProcessorOverrides::default, |entry| entry.overrides))
    }

    /// Sets the processor overrides `user` holds for `action`, from the next
    /// input frame; the defaults remove them.
    pub fn set_processor_overrides(
        &mut self,
        user: InputUser,
        action: ActionId,
        overrides: InputProcessorOverrides,
    ) -> Result<(), BindingError> {
        self.user(user)?;
        let key = self.action_key(action).ok_or(BindingError::UnknownAction)?.to_owned();
        if !overrides.fits() {
            return Err(BindingError::InvalidProcessorOverrides);
        }
        self.user_mut(user)?
            .binding_overrides
            .set_processors(action, key, overrides);
        Ok(())
    }

    pub(crate) fn is_reserved_text_edit_override(&self, slot: &InputBindingSlot, path: &str) -> bool {
        let mut primary_modifier = false;
        if let Some(binding) = find_binding(&self.action_maps, &slot.key) {
            match &binding.source {
                crate::mapping::BindingSource::Composite(crate::mapping::CompositeBinding::OneModifier {
                    modifier,
                    binding: bound,
                }) => {
                    primary_modifier = match slot.part() {
                        InputCompositePart::None => crate::text_edit_keys::is_primary_modifier_path(modifier),
                        InputCompositePart::Modifier => {
                            return crate::text_edit_keys::is_primary_modifier_path(path)
                                && crate::text_edit_keys::is_text_edit_shortcut_letter(bound);
                        }
                        _ => false,
                    };
                }
                crate::mapping::BindingSource::Composite(crate::mapping::CompositeBinding::TwoModifier {
                    modifier1,
                    modifier2,
                    binding: bound,
                }) => {
                    primary_modifier = match slot.part() {
                        InputCompositePart::None => {
                            crate::text_edit_keys::is_primary_modifier_path(modifier1)
                                || crate::text_edit_keys::is_primary_modifier_path(modifier2)
                        }
                        InputCompositePart::Modifier | InputCompositePart::Modifier2 => {
                            return crate::text_edit_keys::is_primary_modifier_path(path)
                                && crate::text_edit_keys::is_text_edit_shortcut_letter(bound);
                        }
                        _ => false,
                    };
                }
                _ => {}
            }
        }
        crate::text_edit_keys::is_non_rebindable_text_edit_key(path, primary_modifier)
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
