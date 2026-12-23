#[cfg(feature = "scripting")]
use alloc::borrow::ToOwned;
use alloc::string::{String, ToString};
#[cfg(feature = "scripting")]
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;

#[cfg(feature = "scripting")]
use acacia_script_fields::ScriptReferenceFieldRegistry;
use uuid::Uuid;

use super::InstanceRootMeta;
use crate::load::remap::{for_each_stored_node_ref, remap_node_refs};
use crate::registry::NodeComponentRegistry;
use crate::{NodeData, NodeError, NodeFile};

/// Remap NodeId values inside the scripts on expanded node-instance members. A
/// script that `references` does not own is left as it is, for the load to
/// judge; `validate_script_owners` rejects one.
///
/// `InstanceRootMeta` supplies occurrence-scoped source UUID mappings, so two
/// instances of the same nested source never alias each other. Plain world
/// nodes keep their already-world-local UUIDs.
#[cfg(feature = "scripting")]
pub fn remap_expanded_script_references(
    node_file: &mut NodeFile,
    instances: &[InstanceRootMeta],
    references: &ScriptReferenceFieldRegistry,
) -> Result<(), NodeError> {
    for_each_expanded_member(node_file, instances, |node, remap| {
        let script_names = node
            .scripts
            .keys()
            .filter(|script_name| references.contains_script(script_name))
            .cloned()
            .collect::<Vec<_>>();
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
                .remap_node_references(&script_name, table, remap)
                .map_err(|_| NodeError::UnclaimedScriptFields {
                    node: node.id,
                    script: script_name,
                })?;
        }
        Ok(())
    })
}

/// Remap the node references of the components on expanded node-instance
/// members, over the same mappings as `remap_expanded_script_references`. A
/// component that `registry` does not know is left as it is, for the load to
/// judge.
pub fn remap_expanded_component_references(
    node_file: &mut NodeFile,
    instances: &[InstanceRootMeta],
    registry: &NodeComponentRegistry,
) -> Result<(), NodeError> {
    for_each_expanded_member(node_file, instances, |node, remap| {
        for (component, value) in &mut node.components {
            for_each_stored_node_ref(registry, component, value, |_, stored| remap_node_refs(stored, remap));
        }
        Ok(())
    })
}

/// Visit every expanded instance member with the function that maps a node id
/// of the member's source to the node it expanded into.
fn for_each_expanded_member(
    node_file: &mut NodeFile,
    instances: &[InstanceRootMeta],
    mut visit: impl FnMut(&mut NodeData, &dyn Fn(&str) -> Option<String>) -> Result<(), NodeError>,
) -> Result<(), NodeError> {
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
                insert_source_mapping(&mut source_to_expanded, source_scope, source_node, member.expanded_id)?;
            }
        }

        for member in &instance.members {
            let Some(&node_index) = node_indices.get(&member.expanded_id) else {
                continue;
            };
            visit(&mut node_file.nodes[node_index], &|stored| {
                let source_node = Uuid::parse_str(stored).ok()?;
                source_to_expanded
                    .get(&(member.source_scope_id, source_node))
                    .map(Uuid::to_string)
            })?;
        }
    }
    Ok(())
}

/// Reject a node file that holds a script no selected host owns.
#[cfg(feature = "scripting")]
pub fn validate_script_owners(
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
