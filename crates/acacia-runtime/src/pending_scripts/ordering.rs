use super::entries::PendingManagedScriptEntry;
use super::script_type_id_from_name;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub(super) struct PendingScriptOrderingFailure {
    pub(super) entity_bits: u64,
    pub(super) entries: Vec<PendingManagedScriptEntry>,
    pub(super) blocked_names: Vec<String>,
}

#[derive(Debug)]
pub(super) struct PendingScriptOrdering {
    pub(super) entries: Vec<PendingManagedScriptEntry>,
    pub(super) failures: Vec<PendingScriptOrderingFailure>,
}

pub(super) fn order_pending_script_entries(
    entries: Vec<PendingManagedScriptEntry>,
    requirements: &BTreeMap<u64, Vec<u64>>,
) -> PendingScriptOrdering {
    let mut ordered = Vec::with_capacity(entries.len());
    let mut failures = Vec::new();
    let mut groups = BTreeMap::<u64, Vec<PendingManagedScriptEntry>>::new();
    for entry in entries {
        groups.entry(entry.entity_bits).or_default().push(entry);
    }

    for (entity_bits, mut group) in groups {
        group.sort_unstable_by(|left, right| left.script_name.cmp(&right.script_name));
        let mut index_by_type = BTreeMap::new();
        for (index, entry) in group.iter().enumerate() {
            index_by_type.insert(script_type_id_from_name(&entry.script_name), index);
        }

        let mut indegrees = vec![0usize; group.len()];
        let mut dependents = vec![Vec::new(); group.len()];
        for (dependent_index, entry) in group.iter().enumerate() {
            let dependent_type = script_type_id_from_name(&entry.script_name);
            let Some(required_types) = requirements.get(&dependent_type) else {
                continue;
            };
            for required_type in required_types {
                let Some(&required_index) = index_by_type.get(required_type) else {
                    continue;
                };
                indegrees[dependent_index] = indegrees[dependent_index].saturating_add(1);
                dependents[required_index].push(dependent_index);
            }
        }

        let mut ready = indegrees
            .iter()
            .enumerate()
            .filter_map(|(index, &indegree)| (indegree == 0).then_some(index))
            .collect::<BTreeSet<_>>();
        let mut order = Vec::with_capacity(group.len());
        while let Some(index) = ready.pop_first() {
            order.push(index);
            for &dependent_index in &dependents[index] {
                let indegree = &mut indegrees[dependent_index];
                *indegree = indegree.saturating_sub(1);
                if *indegree == 0 {
                    ready.insert(dependent_index);
                }
            }
        }

        let mut slots = group.into_iter().map(Some).collect::<Vec<_>>();
        for index in order {
            ordered.push(
                slots[index]
                    .take()
                    .expect("topological order contains every script at most once"),
            );
        }
        let blocked_names = slots
            .iter()
            .filter_map(|entry| entry.as_ref().map(|entry| entry.script_name.clone()))
            .collect::<Vec<_>>();
        if !blocked_names.is_empty() {
            let entries = slots.into_iter().flatten().collect::<Vec<_>>();
            failures.push(PendingScriptOrderingFailure {
                entity_bits,
                entries,
                blocked_names,
            });
        }
    }

    PendingScriptOrdering {
        entries: ordered,
        failures,
    }
}
