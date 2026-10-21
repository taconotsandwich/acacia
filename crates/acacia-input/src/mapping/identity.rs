use super::ActionMapSet;
use crate::config::InputConfigError;
use crate::hash::HashSet;
use crate::{ActionId, MapId};

impl ActionMapSet {
    pub fn action_id(&self, path: &str) -> Option<ActionId> {
        let (map, action) = path.split_once('/')?;
        self.maps
            .get(map)?
            .actions
            .get(action)
            .map(|action| action.action_id)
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
        for scheme in &other.schemes {
            if !candidate
                .schemes
                .iter()
                .any(|existing| existing.name == scheme.name)
            {
                candidate.schemes.push(scheme.clone());
            }
        }
        if candidate.active_scheme.is_none() {
            candidate.active_scheme.clone_from(&other.active_scheme);
        }
        Ok(candidate)
    }
}
