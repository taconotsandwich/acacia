use super::ActionMapSet;
use crate::config::InputConfigError;
use crate::hash::HashSet;
use crate::{ActionId, MapId};

impl ActionMapSet {
    pub fn action_id(&self, path: &str) -> Option<ActionId> {
        let (map, action) = path.split_once('/')?;
        self.maps.get(map)?.actions.get(action).map(|action| action.action_id)
    }

    pub fn map_id(&self, name: &str) -> Option<MapId> {
        self.maps.get(name).map(|map| map.map_id)
    }

    pub(crate) fn validate_identities(&self) -> Result<(), InputConfigError> {
        let mut map_keys = HashSet::default();
        let mut map_ids = HashSet::default();
        let mut action_keys = HashSet::default();
        let mut action_ids = HashSet::default();
        for map in self.maps.values() {
            if map.key.is_empty() || map.map_id.0 == 0 {
                return Err(InputConfigError::InvalidIdentityKey(map.key.clone()));
            }
            if !map_keys.insert(&map.key) {
                return Err(InputConfigError::DuplicateMapKey(map.key.clone()));
            }
            if !map_ids.insert(map.map_id) {
                return Err(InputConfigError::DuplicateMapId(map.map_id.0));
            }
            for action in map.actions.values() {
                let mut binding_ids = HashSet::default();
                for binding in map.bindings.get(&action.action_id).into_iter().flatten() {
                    if let Some(id) = &binding.id {
                        if !id.chars().next().is_some_and(char::is_alphabetic)
                            || id.chars().any(|character| matches!(character, '@' | '#' | '.'))
                        {
                            return Err(InputConfigError::InvalidBindingId(id.clone()));
                        }
                        if !binding_ids.insert((binding.scheme.as_str(), id.as_str())) {
                            return Err(InputConfigError::DuplicateBindingId(format!(
                                "{}@{}#{id}",
                                action.key, binding.scheme
                            )));
                        }
                    }
                }
                if action.key.is_empty() || action.action_id.0 == 0 {
                    return Err(InputConfigError::InvalidIdentityKey(action.key.clone()));
                }
                if !action_keys.insert(&action.key) {
                    return Err(InputConfigError::DuplicateActionKey(action.key.clone()));
                }
                if !action_ids.insert(action.action_id) {
                    return Err(InputConfigError::DuplicateActionId(action.action_id.0));
                }
            }
        }
        for map in self.maps.values() {
            for action in map.actions.values() {
                let named = map
                    .bindings
                    .get(&action.action_id)
                    .into_iter()
                    .flatten()
                    .filter_map(|binding| binding.interaction.as_ref())
                    .flat_map(|interaction| interaction.named_actions());
                for named in named {
                    if !action_ids.contains(named) {
                        return Err(InputConfigError::UnknownInteractionAction(action.key.clone()));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn merged(&self, other: &Self) -> Result<Self, InputConfigError> {
        let mut candidate = self.clone();
        for (name, map) in &other.maps {
            if candidate.maps.contains_key(name) {
                return Err(InputConfigError::DuplicateMapName(name.clone()));
            }
            candidate.maps.insert(name.clone(), map.clone());
        }
        candidate.validate_identities()?;
        candidate.value_schemas.extend(other.value_schemas.clone());
        Ok(candidate)
    }
    pub(crate) fn validate_schemes(&self) -> Result<(), InputConfigError> {
        for map in self.maps.values() {
            for bindings in map.bindings.values() {
                for binding in bindings {
                    if !binding.scheme.is_empty() && !self.schemes.iter().any(|scheme| scheme.name == binding.scheme) {
                        return Err(InputConfigError::UndeclaredScheme(binding.scheme.clone()));
                    }
                }
            }
        }
        Ok(())
    }
}
