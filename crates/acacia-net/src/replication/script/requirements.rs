use std::collections::{BTreeMap, HashSet};

use acacia_scripting_core::field_map::validate_dynamic_field_payload;

use super::super::schema::MAX_SCRIPT_SCHEMA_ROWS;
use super::error::ScriptReplicationError;

const NETWORK_COMPOSITION_DOMAIN: &[u8] = b"acacia.script-network-composition\0v1";
const NETWORK_COMPOSITION_NODE_DOMAIN: &[u8] = b"acacia.script-network-composition-node\0v1";
const NETWORK_COMPOSITION_IDENTITY_DOMAIN: &[u8] =
    b"acacia.script-network-composition-identity\0v1";

pub(super) struct RequiredCompositionPlan {
    pub(super) digests: std::collections::HashMap<u64, u64>,
    requirements: std::collections::HashMap<u64, Vec<u64>>,
}

impl RequiredCompositionPlan {
    pub(super) fn effective_schema_id(
        &self,
        root: u64,
        field_schema_id: u64,
    ) -> Result<u64, ScriptReplicationError> {
        let composition_digest = self.digests.get(&root).copied().ok_or_else(|| {
            ScriptReplicationError::InvalidMetadata(format!(
                "script network composition has no compiled root {root:#018x}"
            ))
        })?;
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(NETWORK_COMPOSITION_DOMAIN);
        hasher.update(&root.to_le_bytes());
        hasher.update(&field_schema_id.to_le_bytes());
        hasher.update(&composition_digest.to_le_bytes());
        Ok(hasher.digest())
    }

    pub(super) fn replicated_dependencies(
        &self,
        root: u64,
        replicated: &HashSet<u64>,
    ) -> Result<Vec<u64>, ScriptReplicationError> {
        let mut pending = self.requirements.get(&root).cloned().ok_or_else(|| {
            ScriptReplicationError::InvalidMetadata(format!(
                "script network composition has no compiled root {root:#018x}"
            ))
        })?;
        let mut visited = HashSet::with_capacity(pending.len());
        let mut dependencies = Vec::new();
        while let Some(script_type_id) = pending.pop() {
            if !visited.insert(script_type_id) {
                continue;
            }
            if replicated.contains(&script_type_id) {
                dependencies.push(script_type_id);
            }
            let required = self.requirements.get(&script_type_id).ok_or_else(|| {
                ScriptReplicationError::InvalidMetadata(format!(
                    "script network composition has no compiled node {script_type_id:#018x}"
                ))
            })?;
            pending.extend(required.iter().copied());
        }
        dependencies.sort_unstable();
        dependencies.dedup();
        Ok(dependencies)
    }
}

struct RequiredCompositionFrame {
    script_type_id: u64,
    identity_digest: u64,
    required: Vec<u64>,
    next_required: usize,
}

pub(super) struct RequiredCompositionNode {
    pub(super) identity_digest: u64,
    pub(super) required: Vec<u64>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum RequiredCompositionVisit {
    Visiting,
    Complete,
}

pub(super) fn required_composition_node(
    entry: &acacia_scripting_core::field_map::FieldBlobEntry,
    canonical_layout_id: u64,
    canonical_network_schema_id: u64,
    execution_order: i32,
    required: Vec<u64>,
) -> Result<RequiredCompositionNode, ScriptReplicationError> {
    let expected_default_blob_len = usize::try_from(entry.blob_size).map_err(|_| {
        ScriptReplicationError::InvalidMetadata(format!(
            "script type {:#018x} blob size does not fit usize",
            entry.type_id
        ))
    })?;
    if entry.default_blob.len() != expected_default_blob_len {
        return Err(ScriptReplicationError::InvalidMetadata(format!(
            "script type {:#018x} declaration-default blob has {} bytes, expected {expected_default_blob_len}",
            entry.type_id,
            entry.default_blob.len()
        )));
    }

    let mut dynamic_fields = BTreeMap::new();
    for field in &entry.dynamic_fields {
        if dynamic_fields.insert(field.name.as_str(), field).is_some() {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script type {:#018x} repeats dynamic field {:?}",
                entry.type_id, field.name
            )));
        }
    }
    let mut dynamic_defaults = entry.dynamic_defaults.iter().collect::<Vec<_>>();
    dynamic_defaults.sort_unstable_by(|left, right| {
        left.name
            .encode_utf16()
            .cmp(right.name.encode_utf16())
            .then_with(|| left.bytes.cmp(&right.bytes))
    });
    for pair in dynamic_defaults.windows(2) {
        if pair[0].name == pair[1].name {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script type {:#018x} repeats declaration default for dynamic field {:?}",
                entry.type_id, pair[0].name
            )));
        }
    }

    let mut identity = xxhash_rust::xxh3::Xxh3::new();
    identity.update(NETWORK_COMPOSITION_IDENTITY_DOMAIN);
    identity.update(&entry.type_id.to_le_bytes());
    identity.update(&canonical_layout_id.to_le_bytes());
    identity.update(&canonical_network_schema_id.to_le_bytes());
    identity.update(&execution_order.to_le_bytes());
    identity.update(&(entry.default_blob.len() as u64).to_le_bytes());
    identity.update(&entry.default_blob);
    identity.update(&(dynamic_defaults.len() as u64).to_le_bytes());
    for default in dynamic_defaults {
        let field = dynamic_fields.get(default.name.as_str()).ok_or_else(|| {
            ScriptReplicationError::InvalidMetadata(format!(
                "script type {:#018x} declares a default for unknown dynamic field {:?}",
                entry.type_id, default.name
            ))
        })?;
        if !validate_dynamic_field_payload(&default.bytes, field) {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script type {:#018x} declaration default for dynamic field {:?} violates its wire layout",
                entry.type_id, default.name
            )));
        }
        identity.update(&(default.name.len() as u64).to_le_bytes());
        identity.update(default.name.as_bytes());
        identity.update(&(default.bytes.len() as u64).to_le_bytes());
        identity.update(&default.bytes);
    }

    Ok(RequiredCompositionNode {
        identity_digest: identity.digest(),
        required,
    })
}

fn validate_required_composition_node(
    script_type_id: u64,
    mut node: RequiredCompositionNode,
) -> Result<RequiredCompositionNode, ScriptReplicationError> {
    node.required.sort_unstable();
    for pair in node.required.windows(2) {
        if pair[0] == pair[1] {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script {:#018x} repeats required type {:#018x}",
                script_type_id, pair[0]
            )));
        }
    }
    if node.required.binary_search(&script_type_id).is_ok() {
        return Err(ScriptReplicationError::InvalidMetadata(format!(
            "script {:#018x} requires itself",
            script_type_id
        )));
    }
    Ok(node)
}

pub(super) fn compile_required_compositions(
    roots: impl IntoIterator<Item = u64>,
    mut node_for: impl FnMut(u64) -> Result<RequiredCompositionNode, ScriptReplicationError>,
) -> Result<RequiredCompositionPlan, ScriptReplicationError> {
    let mut roots = roots.into_iter().collect::<Vec<_>>();
    roots.sort_unstable();
    roots.dedup();

    let mut visits =
        std::collections::HashMap::<u64, RequiredCompositionVisit>::with_capacity(roots.len());
    let mut digests = std::collections::HashMap::<u64, u64>::with_capacity(roots.len());
    let mut requirements = std::collections::HashMap::<u64, Vec<u64>>::with_capacity(roots.len());
    let mut discovered = 0usize;

    for root in roots {
        if visits.get(&root) == Some(&RequiredCompositionVisit::Complete) {
            continue;
        }
        if discovered >= MAX_SCRIPT_SCHEMA_ROWS {
            return Err(ScriptReplicationError::InvalidMetadata(format!(
                "script requirement graph exceeds {MAX_SCRIPT_SCHEMA_ROWS} types"
            )));
        }
        let node = validate_required_composition_node(root, node_for(root)?)?;
        discovered += 1;
        visits.insert(root, RequiredCompositionVisit::Visiting);
        let mut stack = vec![RequiredCompositionFrame {
            script_type_id: root,
            identity_digest: node.identity_digest,
            required: node.required,
            next_required: 0,
        }];

        while let Some(frame) = stack.last_mut() {
            if let Some(required_type_id) = frame.required.get(frame.next_required).copied() {
                frame.next_required += 1;
                match visits.get(&required_type_id) {
                    Some(RequiredCompositionVisit::Complete) => continue,
                    Some(RequiredCompositionVisit::Visiting) => {
                        return Err(ScriptReplicationError::InvalidMetadata(format!(
                            "script requirement graph contains a cycle through {required_type_id:#018x}"
                        )));
                    }
                    None => {}
                }
                if discovered >= MAX_SCRIPT_SCHEMA_ROWS {
                    return Err(ScriptReplicationError::InvalidMetadata(format!(
                        "script requirement graph exceeds {MAX_SCRIPT_SCHEMA_ROWS} types"
                    )));
                }
                let node = validate_required_composition_node(
                    required_type_id,
                    node_for(required_type_id)?,
                )?;
                discovered += 1;
                visits.insert(required_type_id, RequiredCompositionVisit::Visiting);
                stack.push(RequiredCompositionFrame {
                    script_type_id: required_type_id,
                    identity_digest: node.identity_digest,
                    required: node.required,
                    next_required: 0,
                });
                continue;
            }

            let completed = stack
                .pop()
                .expect("the required-composition traversal has a current frame");
            let mut hasher = xxhash_rust::xxh3::Xxh3::new();
            hasher.update(NETWORK_COMPOSITION_NODE_DOMAIN);
            hasher.update(&completed.script_type_id.to_le_bytes());
            hasher.update(&completed.identity_digest.to_le_bytes());
            hasher.update(&(completed.required.len() as u64).to_le_bytes());
            for required_type_id in &completed.required {
                let required_digest = digests.get(required_type_id).copied().ok_or_else(|| {
                    ScriptReplicationError::InvalidMetadata(format!(
                        "script requirement {required_type_id:#018x} was not compiled before its dependent"
                    ))
                })?;
                hasher.update(&required_type_id.to_le_bytes());
                hasher.update(&required_digest.to_le_bytes());
            }
            requirements.insert(completed.script_type_id, completed.required);
            digests.insert(completed.script_type_id, hasher.digest());
            visits.insert(completed.script_type_id, RequiredCompositionVisit::Complete);
        }
    }

    Ok(RequiredCompositionPlan {
        digests,
        requirements,
    })
}
