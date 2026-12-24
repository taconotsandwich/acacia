use crate::ActionId;
use crate::hash::HashMap;
use crate::mapping::ActionMapSet;
use crate::rebind::parts;
use crate::rebind::processor_overrides::InputProcessorOverrides;
use crate::rebind::slots::{BindingSlotKey, find_binding_mut};

/// One user's binding paths and processor overrides, as the user holds them
/// and as a saved document carries them.
#[derive(Debug, Clone, Default)]
pub struct InputBindingOverrides {
    entries: HashMap<BindingSlotKey, BindingOverride>,
    processors: HashMap<ActionId, ProcessorOverride>,
    issues: Vec<super::codec::InputOverrideIssue>,
}

#[derive(Debug, Clone)]
pub(crate) struct BindingOverride {
    pub(crate) path: String,
    pub(crate) action_key: String,
}

/// The processor overrides of one action, with the key the action had when
/// they were set: an action reloaded under another key drops them.
#[derive(Debug, Clone)]
pub(crate) struct ProcessorOverride {
    pub(crate) overrides: InputProcessorOverrides,
    pub(crate) action_key: String,
}

impl InputBindingOverrides {
    /// How many binding paths and actions' processor overrides it holds.
    pub fn len(&self) -> usize {
        self.entries.len() + self.processors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.processors.is_empty()
    }

    pub(crate) fn apply(&self, maps: &mut ActionMapSet) {
        self.apply_paths(maps);
        for (action, entry) in &self.processors {
            for map in maps.maps.values_mut() {
                let Some(definition) = map
                    .actions
                    .values()
                    .find(|definition| definition.action_id == *action && definition.key == entry.action_key)
                else {
                    continue;
                };
                for binding in map.bindings.get_mut(action).into_iter().flatten() {
                    entry.overrides.apply(&definition.value_type, binding);
                }
            }
        }
    }

    fn apply_paths(&self, maps: &mut ActionMapSet) {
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
        self.entries.insert(key, BindingOverride { path, action_key });
    }

    pub(crate) fn remove(&mut self, key: &BindingSlotKey) -> Option<BindingOverride> {
        self.entries.remove(key)
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn processors(&self, action: ActionId) -> Option<&ProcessorOverride> {
        self.processors.get(&action)
    }

    pub(crate) fn set_processors(&mut self, action: ActionId, action_key: String, overrides: InputProcessorOverrides) {
        if overrides == InputProcessorOverrides::default() {
            self.processors.remove(&action);
        } else {
            self.processors
                .insert(action, ProcessorOverride { overrides, action_key });
        }
    }

    pub(crate) fn processor_entries(&self) -> impl Iterator<Item = (ActionId, &ProcessorOverride)> {
        self.processors.iter().map(|(action, entry)| (*action, entry))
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

pub(crate) fn saved_key(key: &BindingSlotKey, action_key: &str) -> String {
    let binding = match &key.binding {
        crate::rebind::slots::BindingIdentity::Id(id) => id.clone(),
        crate::rebind::slots::BindingIdentity::Index(index) => index.to_string(),
    };
    let mut result = format!("{action_key}@{}#{binding}", key.scheme);
    if let Some(part) = parts::part_name(key.part) {
        result.push('.');
        result.push_str(part);
    }
    result
}

impl InputBindingOverrides {
    pub fn issues(&self) -> &[super::codec::InputOverrideIssue] {
        &self.issues
    }

    pub fn to_toml(&self) -> String {
        let (entries, _) = self.serializable_entries();
        let processors: std::collections::BTreeMap<_, _> = self
            .processors
            .values()
            .map(|entry| (entry.action_key.clone(), entry.overrides))
            .collect();
        super::codec::encode(&entries, &processors)
    }

    pub(crate) fn saved_snapshot(&self) -> Self {
        let (entries, issues) = self.serializable_entries();
        let mut snapshot = self.clone();
        snapshot
            .entries
            .retain(|key, entry| entries.contains_key(&saved_key(key, &entry.action_key)));
        snapshot.issues.extend(issues);
        snapshot
    }

    fn serializable_entries(
        &self,
    ) -> (
        std::collections::BTreeMap<String, String>,
        Vec<super::codec::InputOverrideIssue>,
    ) {
        let mut grouped = std::collections::BTreeMap::<String, Option<String>>::new();
        for (key, entry) in &self.entries {
            let text = saved_key(key, &entry.action_key);
            match grouped.entry(text) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(Some(entry.path.clone()));
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    slot.insert(None);
                }
            }
        }
        let mut entries = std::collections::BTreeMap::new();
        let mut issues = Vec::new();
        for (key, path) in grouped {
            if let Some(path) = path {
                entries.insert(key, path);
            } else {
                issues.push(super::codec::InputOverrideIssue {
                    key,
                    reason: "ambiguous persisted slot key".into(),
                });
            }
        }
        (entries, issues)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&BindingSlotKey, &BindingOverride)> {
        self.entries.iter()
    }

    pub(crate) fn set_issues(&mut self, issues: Vec<super::codec::InputOverrideIssue>) {
        self.issues = issues;
    }

    pub(crate) fn push_issue(&mut self, issue: super::codec::InputOverrideIssue) {
        self.issues.push(issue);
    }
}
