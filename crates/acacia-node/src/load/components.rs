use alloc::string::{String, ToString};

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use acacia_api_desc::DescriptorKey;
use acacia_core::__private::collections::{HashMap, HashSet};
use acacia_core::Entity;
use acacia_ecs::World;
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{DecodedComponentPayload, NodeData, NodeFile, decode_stored_fields, try_decode_component_payload};
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::format::parse_node_file;
use super::remap::{remap_authoring_uuid, remap_component_node_refs};
use super::tree::load_parsed;
use super::validation::NodeLoadResult;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::validation::{detect_transform_conflicts, explicit_transform_3d_ids};

fn validate_component_enablement(
    world: &World,
    descriptor: &NodeComponentDescriptor,
    value: &acacia_binary::Value,
) -> Result<(), NodeError> {
    if !world.component_is_enableable(descriptor.type_id)
        && value
            .as_table()
            .and_then(|table| table.get(crate::COMPONENT_METADATA_TABLE))
            .and_then(acacia_binary::Value::as_table)
            .is_some_and(|metadata| metadata.contains_key(crate::COMPONENT_ENABLED_FIELD))
    {
        return Err(NodeError::ComponentDeserialize {
            component: descriptor.name.to_string(),
            message: "component does not support enablement metadata".to_string(),
        });
    }
    Ok(())
}

fn component_identity(_component_name: &str, payload: &DecodedComponentPayload) -> String {
    payload.descriptor_id.to_string()
}

fn resolve_component_for_payload<'a>(
    registry: &'a NodeComponentRegistry,
    component_name: &str,
    payload: &DecodedComponentPayload,
) -> Result<&'a NodeComponentDescriptor, NodeError> {
    if let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) {
        return Ok(descriptor);
    }
    if let Some(error) = registry
        .group_by_descriptor_id(payload.descriptor_id)
        .and_then(|group| registry.group_error(group))
    {
        return Err(error);
    }
    Err(NodeError::UnknownComponent(component_identity(component_name, payload)))
}

/// Decode every component of `node` onto `entity`. `authoring_to_new` maps the
/// file's node ids to the ids its nodes were spawned with, when those differ.
pub(super) fn deserialize_node_components(
    world: &mut World,
    registry: &NodeComponentRegistry,
    entity: Entity,
    node: &NodeData,
    authoring_to_new: Option<&HashMap<Uuid, Uuid>>,
) -> Result<(), NodeError> {
    for (component_name, value) in &node.components {
        #[cfg(any(feature = "authoring", all(test, feature = "std")))]
        if let Some(descriptor) = registry.get_by_name(component_name) {
            deserialize_authored_component(world, entity, descriptor, value, authoring_to_new)?;
            continue;
        }

        if component_name.parse::<acacia_api_desc::DescriptorId>().is_err() {
            #[cfg(any(feature = "authoring", all(test, feature = "std")))]
            if component_name.contains('.')
                && let Ok(descriptor_key) = DescriptorKey::new(component_name.clone())
            {
                if let Some(descriptor) = registry.get_by_descriptor_key(&descriptor_key) {
                    deserialize_authored_component(world, entity, descriptor, value, authoring_to_new)?;
                    continue;
                }
                if let Some(error) = registry.group_error(&descriptor_key) {
                    return Err(error);
                }
            }
            if let Some(error) = registry
                .group_named(component_name)
                .and_then(|group| registry.group_error(group))
            {
                return Err(error);
            }

            return Err(NodeError::UnknownComponent(component_name.clone()));
        }

        // Stable descriptor-id path: the key must parse as a `DescriptorId`
        // UUID and the value must follow the `fields = { <field-id> = ... }`
        // schema. Used by the editor's serialize-out path.
        let payload =
            try_decode_component_payload(component_name, value).map_err(|error| NodeError::ComponentDeserialize {
                component: component_name.clone(),
                message: error.to_string(),
            })?;
        let descriptor = resolve_component_for_payload(registry, component_name, &payload)?;
        validate_component_enablement(world, descriptor, value)?;
        let stored = registry.stored_fields(descriptor.name);
        let fields =
            decode_stored_fields(&descriptor.component_descriptor, stored, &payload.fields).map_err(|error| {
                NodeError::ComponentDeserialize {
                    component: descriptor.name.to_string(),
                    message: error.to_string(),
                }
            })?;
        deserialize_fields(world, entity, descriptor, fields, authoring_to_new)?;
        if world.component_is_enableable(descriptor.type_id) {
            world.set_instance_enabled_by_id(entity, descriptor.type_id, 0, payload.enabled);
        }
    }

    Ok(())
}

fn deserialize_fields(
    world: &mut World,
    entity: Entity,
    descriptor: &NodeComponentDescriptor,
    mut fields: acacia_binary::Table,
    authoring_to_new: Option<&HashMap<Uuid, Uuid>>,
) -> Result<(), NodeError> {
    if let Some(authoring_to_new) = authoring_to_new {
        remap_component_node_refs(&descriptor.component_descriptor, &mut fields, |stored| {
            remap_authoring_uuid(stored, authoring_to_new)
        });
    }
    (descriptor.deserialize_fn)(world, entity, &acacia_binary::Value::Table(fields))
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn deserialize_authored_component(
    world: &mut World,
    entity: Entity,
    descriptor: &NodeComponentDescriptor,
    value: &acacia_binary::Value,
    authoring_to_new: Option<&HashMap<Uuid, Uuid>>,
) -> Result<(), NodeError> {
    let error = |message: &str| NodeError::ComponentDeserialize {
        component: descriptor.name.to_string(),
        message: message.to_string(),
    };
    let table = value
        .as_table()
        .ok_or_else(|| error("component payload must be a table"))?;
    crate::file::metadata::validate_component_table_metadata(table).map_err(error)?;
    validate_component_enablement(world, descriptor, value)?;
    let fields = crate::file::metadata::component_fields_without_metadata(table);
    deserialize_fields(world, entity, descriptor, fields, authoring_to_new)?;
    if world.component_is_enableable(descriptor.type_id) {
        world.set_instance_enabled_by_id(
            entity,
            descriptor.type_id,
            0,
            crate::file::metadata::component_table_enabled(table),
        );
    }
    Ok(())
}

/// Load a node file from a TOML string into a World.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn load_node(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
) -> Result<NodeLoadResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    load_parsed(world, registry, node_file, &explicit_3d, None)
}

/// Like [`load_node`], but first expands any node instance nodes via
/// `resolver` (delta-merging their `overrides`) so instances materialize into
/// the world. Instance roots receive [`crate::NodeInstance`]; every expanded
/// member receives [`crate::NodeInstanceSource`].
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn load_node_with_resolver(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    resolver: &mut dyn crate::node_instance::NodeInstanceResolver,
) -> Result<NodeLoadResult, NodeError> {
    detect_transform_conflicts(toml_str)?;
    // Explicit-3d presence comes from the top-level file's raw text. Nodes
    // synthesized by instance expansion are validated by the strict instance
    // override path.
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    #[cfg(feature = "scripting")]
    let (mut expanded, metas) = {
        let references = world
            .get_resource::<acacia_script_fields::ScriptReferenceFieldRegistry>()
            .map(|registry| registry.clone())
            .unwrap_or_default();
        #[cfg(feature = "managed-scripting")]
        let field_map = world.get_resource::<acacia_script_fields::field_map::FieldMapResource>();
        let schemas = crate::node_instance::ScriptSchemas {
            #[cfg(feature = "managed-scripting")]
            field_map: field_map.as_deref(),
            script_fields: &references,
        };
        let (mut expanded, metas) =
            crate::node_instance::expand_all_instances_with_schemas(node_file, resolver, schemas)?;
        crate::node_instance::validate_script_owners(&expanded, &references)?;
        crate::node_instance::remap_expanded_script_references(&mut expanded, &metas, &references)?;
        (expanded, metas)
    };
    #[cfg(not(feature = "scripting"))]
    let (mut expanded, metas) = crate::node_instance::expand_all_instances(node_file, resolver)?;
    #[cfg(not(feature = "scripting"))]
    if let Some((node, script)) = expanded
        .nodes
        .iter()
        .find_map(|node| node.scripts.keys().next().map(|script| (node.id, script.clone())))
    {
        return Err(NodeError::UnclaimedScriptFields { node, script });
    }
    crate::node_instance::remap_expanded_component_references(&mut expanded, &metas, registry)?;
    load_parsed(world, registry, expanded, &explicit_3d, Some(metas))
}

/// Load an already-parsed world document into `world`, preserving authored node
/// UUIDs. Unlike reusable node-asset instantiation, a world document may have
/// one or more root nodes.
pub fn load_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<NodeLoadResult, NodeError> {
    #[cfg(feature = "dimension-3d")]
    let explicit_3d: HashSet<Uuid> = node_file
        .nodes
        .iter()
        .filter(|node| node.transform_3d.is_some())
        .map(|node| node.id)
        .collect();
    #[cfg(not(feature = "dimension-3d"))]
    let explicit_3d = HashSet::new();
    load_parsed(world, registry, node_file.clone(), &explicit_3d, None)
}
