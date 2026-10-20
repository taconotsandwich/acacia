use super::*;
use std::collections::BTreeSet;

use crate::state::Node;

impl EditorState {
    pub(in crate::state) fn restore_instance_reference_roots(
        &self,
        node: &mut Node,
        baseline: &SerializedReferenceTable,
        roots: &[u64],
    ) -> Result<BTreeMap<u64, u64>, String> {
        if roots.iter().all(|rid| *rid == 0) {
            return Ok(BTreeMap::new());
        }
        let schema = self
            .reference_schema
            .as_ref()
            .ok_or_else(|| "field-map reference schema is unavailable".to_string())?;
        let mut needed = BTreeSet::new();
        let mut pending: VecDeque<u64> = roots.iter().copied().collect();
        while let Some(rid) = pending.pop_front() {
            if rid == 0 || !needed.insert(rid) {
                continue;
            }
            let entry = baseline
                .get(rid)
                .ok_or_else(|| format!("source reference RID {rid} is missing"))?;
            for role in entry_roles(schema, entry)? {
                pending.push_back(role.target().get());
            }
        }
        let before = node.clone();
        let mut conflicts: BTreeSet<u64> = needed
            .iter()
            .copied()
            .filter(|rid| {
                before
                    .refs
                    .get(*rid)
                    .is_some_and(|entry| Some(entry) != baseline.get(*rid))
            })
            .collect();
        loop {
            let mut changed = false;
            for rid in &needed {
                if conflicts.contains(rid) {
                    continue;
                }
                let Some(entry) = before.refs.get(*rid) else {
                    continue;
                };
                if entry_roles(schema, entry)?
                    .iter()
                    .any(|role| conflicts.contains(&role.target().get()))
                {
                    conflicts.insert(*rid);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut occupied = before.refs.clone();
        let mut mapping = BTreeMap::new();
        for rid in conflicts {
            let replacement = lowest_unused_rid(&occupied, Some(baseline))?;
            occupied.insert(
                replacement,
                before
                    .refs
                    .get(rid)
                    .expect("a conflict holds an entry")
                    .clone(),
            )?;
            mapping.insert(rid, replacement);
        }
        let remap =
            |id: ReferenceId| ReferenceId::new(mapping.get(&id.get()).copied().unwrap_or(id.get()));
        let mut refs = SerializedReferenceTable::new();
        for (rid, entry) in before.refs.entries() {
            let payload = ReferencePayload::new(entry.fixed().to_vec(), entry.dynamic().clone());
            let payload = schema
                .remap_owner_payload_references(
                    SerializedTypeOwnerKind::Reference,
                    entry.type_id(),
                    &payload,
                    remap,
                )
                .map_err(|error| error.to_string())?;
            let entry = SerializedReferenceEntry::new(
                entry.type_id(),
                payload.fixed().to_vec(),
                payload.dynamic().clone(),
            )?;
            refs.insert(mapping.get(&rid).copied().unwrap_or(rid), entry)?;
        }
        for rid in needed {
            if refs.get(rid).is_none() {
                refs.insert(
                    rid,
                    baseline
                        .get(rid)
                        .expect("the source graph was traversed")
                        .clone(),
                )?;
            }
        }
        node.refs = refs;
        self.remap_reverted_reference_owners(&before, node, schema, &mapping)?;
        Ok(mapping)
    }

    fn remap_reverted_reference_owners(
        &self,
        before: &Node,
        after: &mut Node,
        schema: &ReferenceSchema,
        mapping: &BTreeMap<u64, u64>,
    ) -> Result<(), String> {
        if mapping.is_empty() {
            return Ok(());
        }
        let components = before
            .components
            .keys()
            .filter(|name| {
                self.find_component_descriptor(name)
                    .is_some_and(|descriptor| {
                        descriptor
                            .fields
                            .iter()
                            .any(|field| field.ty.contains_reference())
                    })
            })
            .map(|name| ReferenceFieldOwner::Component(name));
        let scripts = before
            .scripts
            .keys()
            .filter(|name| {
                self.find_script_behavior(name).is_some_and(|behavior| {
                    behavior
                        .descriptor
                        .fields
                        .iter()
                        .any(|field| field.ty.contains_reference())
                })
            })
            .map(|name| ReferenceFieldOwner::Script(name));
        for owner in components.chain(scripts) {
            let roles = self
                .owner_reference_roles(before, owner)
                .map_err(|error| error.to_string())?;
            if !roles.iter().any(|role| mapping.contains_key(&role.target)) {
                continue;
            }
            let type_id = self
                .serialized_owner_type_id(owner)
                .map_err(|error| error.to_string())?;
            let layout = self
                .reference_owner_layouts
                .get(&type_id)
                .ok_or_else(|| "field-map owner layout is unavailable".to_string())?;
            let table = owner_table(before, owner).map_err(|error| error.to_string())?;
            let payload = encode_owner_payload(layout, table)?;
            let mapped = schema
                .remap_owner_payload_references(
                    SerializedTypeOwnerKind::Script,
                    type_id,
                    &payload,
                    |id| ReferenceId::new(mapping.get(&id.get()).copied().unwrap_or(id.get())),
                )
                .map_err(|error| error.to_string())?;
            let roles = schema
                .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, type_id, &payload)
                .map_err(|error| error.to_string())?;
            for role in roles
                .iter()
                .filter(|role| mapping.contains_key(&role.target().get()))
            {
                let path = reference_role_path(role);
                let segments = parse_field_path(&path)
                    .ok_or_else(|| format!("malformed reference path '{path}'"))?;
                let root_type = self
                    .reference_root_type(owner, &path, &segments)
                    .map_err(|error| error.to_string())?;
                let table = owner_table_mut(after, owner).map_err(|error| error.to_string())?;
                apply_replaced_role_to_table(
                    layout,
                    role.slot(),
                    &mapped,
                    table,
                    &segments,
                    &root_type,
                )?;
            }
        }
        Ok(())
    }
}

fn entry_roles(
    schema: &ReferenceSchema,
    entry: &SerializedReferenceEntry,
) -> Result<Vec<ReferencePayloadRole>, String> {
    let payload = ReferencePayload::new(entry.fixed().to_vec(), entry.dynamic().clone());
    schema
        .owner_payload_reference_roles(
            SerializedTypeOwnerKind::Reference,
            entry.type_id(),
            &payload,
        )
        .map_err(|error| error.to_string())
}

pub(super) fn remapped_role_slot(
    schema: &ReferenceSchema,
    type_id: u64,
    payload: &ReferencePayload,
    original: &ReferencePayloadRole,
    mapping: &BTreeMap<u64, u64>,
) -> Result<ReferenceEdgeSlot, String> {
    let target = mapping
        .get(&original.target().get())
        .copied()
        .unwrap_or(original.target().get());
    let roles = schema
        .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, type_id, payload)
        .map_err(|error| error.to_string())?;
    if roles
        .iter()
        .any(|role| role.slot() == original.slot() && role.target().get() == target)
    {
        return Ok(original.slot().clone());
    }
    roles
        .iter()
        .find(|role| {
            role.target().get() == target
                && role.storage() == original.storage()
                && matches!((role.slot(), original.slot()), (
                ReferenceEdgeSlot::Dynamic { field: a, aggregate_path: a_path, .. },
                ReferenceEdgeSlot::Dynamic { field: b, aggregate_path: b_path, .. }
            ) if a == b && a_path == b_path)
        })
        .map(|role| role.slot().clone())
        .ok_or_else(|| "remapped reference role is missing".to_string())
}
