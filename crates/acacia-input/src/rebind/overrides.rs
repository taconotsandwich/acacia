use crate::hash::HashMap;
use crate::mapping::ActionMapSet;
use crate::rebind::parts;
use crate::rebind::slots::{find_binding_mut, BindingSlotKey};

#[derive(Debug, Clone, Default)]
pub struct BindingOverrides {
    entries: HashMap<BindingSlotKey, BindingOverride>,
}

#[derive(Debug, Clone)]
pub(crate) struct BindingOverride {
    pub(crate) path: String,
    pub(crate) action_key: String,
}

impl BindingOverrides {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn apply(&self, maps: &mut ActionMapSet) {
        for (key, value) in &self.entries {
            if !maps
                .maps
                .values()
                .flat_map(|map| map.actions.values())
                .any(|action| action.action_id == key.action && action.key == value.action_key)
            {
                continue;
            }
            if let Some(binding) = find_binding_mut(maps, key) {
                let _ = parts::replace_path(&mut binding.source, key.part, &value.path);
            }
        }
    }

    pub(crate) fn get(&self, key: &BindingSlotKey) -> Option<&BindingOverride> {
        self.entries.get(key)
    }

    pub(crate) fn insert(&mut self, key: BindingSlotKey, action_key: String, path: String) {
        self.entries
            .insert(key, BindingOverride { path, action_key });
    }

    pub(crate) fn remove(&mut self, key: &BindingSlotKey) -> Option<BindingOverride> {
        self.entries.remove(key)
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn effective(&self, maps: &ActionMapSet) -> Option<ActionMapSet> {
        if self.is_empty() {
            return None;
        }
        let mut effective = maps.clone();
        self.apply(&mut effective);
        Some(effective)
    }
}
