use alloc::borrow::ToOwned;
use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;

use acacia_scripting_core::ScriptReferenceFieldRegistry;
use uuid::Uuid;

use super::InstanceRootMeta;
use crate::{NodeError, NodeFile};

/// Validate every authored script owner and remap NodeRef values inside
/// expanded node-instance members.
///
/// `InstanceRootMeta` supplies occurrence-scoped source UUID mappings, so two
/// instances of the same nested source never alias each other. Plain world
/// nodes are ownership-validated but keep their already-world-local UUIDs.
pub fn remap_expanded_script_references(
    node_file: &mut NodeFile,
    instances: &[InstanceRootMeta],
    references: &ScriptReferenceFieldRegistry,
) -> Result<(), NodeError> {
    validate_script_owners(node_file, references)?;

    let node_indices = node_file
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id, index))
        .collect::<HashMap<_, _>>();

    for instance in instances {
        let mut source_to_expanded = HashMap::<(Uuid, Uuid), Uuid>::new();
        for member in &instance.members {
            insert_source_mapping(
                &mut source_to_expanded,
                member.source_scope_id,
                member.source_node_id,
                member.expanded_id,
            )?;
            for &(source_scope, source_node) in &member.reference_aliases {
                insert_source_mapping(
                    &mut source_to_expanded,
                    source_scope,
                    source_node,
                    member.expanded_id,
                )?;
            }
        }

        for member in &instance.members {
            let Some(&node_index) = node_indices.get(&member.expanded_id) else {
                continue;
            };
            let node = &mut node_file.nodes[node_index];
            let script_names = node.scripts.keys().cloned().collect::<Vec<_>>();
            for script_name in script_names {
                let table = node
                    .scripts
                    .get_mut(&script_name)
                    .and_then(acacia_binary::Value::as_table_mut)
                    .ok_or_else(|| NodeError::ScriptFieldNormalization {
                        script: script_name.clone(),
                        message: "authored script fields must be a table".to_owned(),
                    })?;
                references
                    .remap_node_references(&script_name, table, |stored| {
                        let source_node = Uuid::parse_str(stored).ok()?;
                        source_to_expanded
                            .get(&(member.source_scope_id, source_node))
                            .map(Uuid::to_string)
                    })
                    .map_err(|_| NodeError::UnclaimedScriptFields {
                        node: node.id,
                        script: script_name,
                    })?;
            }
        }
    }
    Ok(())
}

fn validate_script_owners(
    node_file: &NodeFile,
    references: &ScriptReferenceFieldRegistry,
) -> Result<(), NodeError> {
    for node in &node_file.nodes {
        for (script_name, fields) in &node.scripts {
            if !references.contains_script(script_name) {
                return Err(NodeError::UnclaimedScriptFields {
                    node: node.id,
                    script: script_name.clone(),
                });
            }
            if fields.as_table().is_none() {
                return Err(NodeError::ScriptFieldNormalization {
                    script: script_name.clone(),
                    message: "authored script fields must be a table".to_owned(),
                });
            }
        }
    }
    Ok(())
}

fn insert_source_mapping(
    mappings: &mut HashMap<(Uuid, Uuid), Uuid>,
    source_scope: Uuid,
    source_node: Uuid,
    expanded: Uuid,
) -> Result<(), NodeError> {
    match mappings.insert((source_scope, source_node), expanded) {
        Some(existing) if existing != expanded => Err(NodeError::AmbiguousInstanceReference {
            source_scope,
            source_node,
        }),
        _ => Ok(()),
    }
}
