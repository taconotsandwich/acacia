pub(super) use acacia_core::__private::collections::HashSet;
pub(super) use alloc::sync::Arc;
pub(super) use std::fs;
pub(super) use std::path::Path;

pub(super) use acacia_core::Entity;
pub(super) use acacia_ecs::hierarchy::{Children, Parent};
pub(super) use acacia_ecs::tags::Name;
#[cfg(feature = "dimension-2d")]
pub(super) use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
pub(super) use acacia_ecs::transform3d::LocalTransform3D;
pub(super) use acacia_ecs::World;
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::field_map::{
    blob_to_value_table, canonicalize_authored_script_table, dynamic_binary_to_value,
    dynamic_value_to_binary, AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
    FieldMapResource, DYNAMIC_TAG_AGGREGATE,
};
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::script_type_map::ScriptTypeMap;
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::{
    ManagedScriptStore, PendingScriptFieldOrigin, PendingScriptFields, ReferencePayload,
    ScriptReferenceTable,
};
pub(super) use uuid::Uuid;

pub(super) use crate::error::NodeError;
#[cfg(feature = "dimension-2d")]
pub(super) use crate::file::TransformData2D;
#[cfg(feature = "dimension-3d")]
pub(super) use crate::file::TransformData3D;
#[cfg(feature = "managed-scripting")]
pub(super) use crate::file::COMPONENT_METADATA_TABLE;
pub(super) use crate::file::{
    component_storage_key, encode_component_payload, set_component_table_enabled, NodeData,
    NodeFile, NodeHeader, NodeSettings, SerializedReferenceTable,
};
pub(super) use crate::instance::NodeInstance;
pub(super) use crate::plugin::{node_dimension, NodeDimension};
pub(super) use crate::registry::NodeComponentRegistry;

use super::output::*;
#[cfg(feature = "managed-scripting")]
use super::scripts::collect_script_tables;

/// The serializer emits the strict node format: every node carries an explicit
/// `dimension` key and at most one transform table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootCountPolicy {
    ExactlyOne,
    OneOrMore,
}

/// Serialize a set of World entities into a `NodeFile`.
pub fn save_node(
    world: &World,
    registry: &NodeComponentRegistry,
    node_id: Uuid,
    node_name: &str,
    entities: &[Entity],
) -> Result<NodeFile, NodeError> {
    save_node_with_root_policy(
        world,
        registry,
        node_id,
        node_name,
        entities,
        RootCountPolicy::ExactlyOne,
    )
}

pub(crate) fn save_node_with_root_policy(
    world: &World,
    registry: &NodeComponentRegistry,
    node_id: Uuid,
    node_name: &str,
    entities: &[Entity],
    root_policy: RootCountPolicy,
) -> Result<NodeFile, NodeError> {
    let header = NodeHeader {
        id: node_id,
        name: node_name.to_string(),
        format_version: crate::NODE_FILE_FORMAT,
        settings: NodeSettings::default(),
    };

    let authored_entities = entities
        .iter()
        .filter_map(|&entity| {
            world
                .get_entity_id(entity)
                .map(|entity_id| (entity, entity_id))
        })
        .collect::<Vec<_>>();
    let entity_set: HashSet<Entity> = authored_entities
        .iter()
        .map(|(entity, _)| *entity)
        .collect();
    let root_count = count_roots(world, &authored_entities, &entity_set);
    let valid_root_count = match root_policy {
        RootCountPolicy::ExactlyOne => root_count == 1,
        RootCountPolicy::OneOrMore => root_count >= 1,
    };
    if !valid_root_count {
        return Err(NodeError::InvalidRootCount(root_count));
    }

    let mut nodes = Vec::with_capacity(authored_entities.len());

    for (entity, uuid) in authored_entities {
        let name = world
            .get_component::<Name>(entity)
            .map(|n| n.0.clone())
            .unwrap_or_else(|| format!("Entity_{}", uuid.as_simple()));

        // The `NodeDimension` marker is authoritative: it -- not transform-
        // component presence -- decides the node's kind, the `dimension` key
        // written below, and which single transform table (if any) is emitted.
        // A general node emits no transform table, a 2D node only `transform_2d`,
        // a 3D node only `transform_3d` (even at identity). Refuse to serialize an
        // entity whose marker and component set disagree.
        #[cfg(feature = "dimension-2d")]
        let lt2d = world
            .get_component::<LocalTransform2D>(entity)
            .map(|transform| *transform);
        #[cfg(feature = "dimension-3d")]
        let lt3d = world
            .get_component::<LocalTransform3D>(entity)
            .map(|transform| *transform);
        let dimension = node_dimension(world, entity)
            .ok_or_else(|| missing_dimension_marker_error(uuid, &name))?;
        #[cfg(feature = "dimension-3d")]
        let mut transform_3d_data: Option<TransformData3D> = None;
        #[cfg(feature = "dimension-2d")]
        let mut transform_2d_data: Option<TransformData2D> = None;
        match dimension {
            NodeDimension::General => {
                #[cfg(feature = "dimension-3d")]
                if lt3d.is_some() {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked General but carries a transform component",
                    ));
                }
                #[cfg(feature = "dimension-2d")]
                if lt2d.is_some() {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked General but carries a transform component",
                    ));
                }
            }
            NodeDimension::D2 => {
                #[cfg(feature = "dimension-2d")]
                {
                    let Some(lt2) = lt2d else {
                        return Err(marker_component_mismatch(
                            uuid,
                            &name,
                            "is marked 2D but has no LocalTransform2D component",
                        ));
                    };
                    #[cfg(feature = "dimension-3d")]
                    if lt3d.is_some() {
                        return Err(marker_component_mismatch(
                            uuid,
                            &name,
                            "is marked 2D but also carries a LocalTransform3D component",
                        ));
                    }
                    transform_2d_data = Some(TransformData2D {
                        metadata: crate::ComponentMetadata {
                            enabled: world.is_component_enabled::<LocalTransform2D>(entity),
                        },
                        position: [lt2.position.x, lt2.position.y],
                        rotation: lt2.rotation,
                        scale: [lt2.scale.x, lt2.scale.y],
                    });
                }
                #[cfg(not(feature = "dimension-2d"))]
                return Err(marker_component_mismatch(
                    uuid,
                    &name,
                    "is marked 2D but the dimension-2d engine slice is not built",
                ));
            }
            NodeDimension::D3 => {
                #[cfg(feature = "dimension-3d")]
                {
                    let Some(lt) = lt3d else {
                        return Err(marker_component_mismatch(
                            uuid,
                            &name,
                            "is marked 3D but has no LocalTransform3D component",
                        ));
                    };
                    #[cfg(feature = "dimension-2d")]
                    if lt2d.is_some() {
                        return Err(marker_component_mismatch(
                            uuid,
                            &name,
                            "is marked 3D but also carries a LocalTransform2D component",
                        ));
                    }
                    transform_3d_data = Some(TransformData3D {
                        metadata: crate::ComponentMetadata {
                            enabled: world.is_component_enabled::<LocalTransform3D>(entity),
                        },
                        position: [lt.position.x, lt.position.y, lt.position.z],
                        rotation: [lt.rotation.x, lt.rotation.y, lt.rotation.z, lt.rotation.w],
                        scale: [lt.scale.x, lt.scale.y, lt.scale.z],
                    });
                }
                #[cfg(not(feature = "dimension-3d"))]
                return Err(marker_component_mismatch(
                    uuid,
                    &name,
                    "is marked 3D but the dimension-3d engine slice is not built",
                ));
            }
        };

        let parent_uuid = match world
            .get_component::<Parent>(entity)
            .filter(|p| entity_set.contains(&p.0))
        {
            Some(parent) => world.get_entity_id(parent.0),
            None => None,
        };

        let order = derive_sibling_order(world, entity);

        let mut components = acacia_binary::Table::new();
        for descriptor in registry.descriptors() {
            // LocalTransform3D / LocalTransform2D are stored in the dedicated
            // `transform_3d` / `transform_2d` fields. Global transforms are
            // derived at runtime and should not be persisted.
            if matches!(
                descriptor.name,
                "LocalTransform3D" | "GlobalTransform3D" | "LocalTransform2D" | "GlobalTransform2D"
            ) {
                continue;
            }
            let Some(serialize_fn) = descriptor.serialize_fn.as_ref() else {
                continue;
            };
            if let Some(value) = serialize_fn(world, entity)? {
                let mut payload = encode_component_payload(&descriptor.component_descriptor, value)
                    .map_err(|message| NodeError::ComponentDeserialize {
                        component: descriptor.name.to_string(),
                        message,
                    })?;
                set_component_table_enabled(
                    payload
                        .as_table_mut()
                        .expect("encoded component is a table"),
                    world.is_instance_enabled_by_id(entity, descriptor.type_id, 0),
                );
                components.insert(component_storage_key(descriptor.descriptor.id), payload);
            }
        }

        #[cfg(feature = "managed-scripting")]
        let scripts = collect_script_tables(world, entity, uuid)?;
        // Without the `scripting` feature no managed-script state can exist in
        // the world (the staging component types are not even linked), so the
        // serialized `scripts` table is exactly empty.
        #[cfg(not(feature = "managed-scripting"))]
        let scripts = acacia_binary::Table::new();

        #[cfg(feature = "managed-scripting")]
        let refs = collect_reference_table(world, registry, entity, uuid, &components, &scripts)?;
        #[cfg(not(feature = "managed-scripting"))]
        let refs = SerializedReferenceTable::new();

        // Persist node instance data if the entity is a node instance root.
        let instance = world
            .get_component::<NodeInstance>(entity)
            .map(|inst| Arc::from(inst.source_path.as_str()));

        nodes.push(NodeData {
            id: uuid,
            name: Arc::from(name),
            order,
            parent: parent_uuid,
            // Authoritative dimension key, taken from the marker. Emitted on
            // every node in the strict format.
            dimension: Some(Arc::from(dimension.as_serialized_key())),
            #[cfg(feature = "dimension-3d")]
            transform_3d: transform_3d_data,
            #[cfg(feature = "dimension-2d")]
            transform_2d: transform_2d_data,
            components,
            scripts,
            refs,
            instance,
            overrides: None,
        });
    }

    // Sort nodes in canonical BFS order (roots first, then children, then
    // grandchildren, siblings ordered by `order` field) so that save -> load
    // -> save produces identical TOML.
    let nodes = topological_sort_nodes(nodes);

    Ok(NodeFile { header, nodes })
}

#[cfg(feature = "managed-scripting")]
fn collect_reference_table(
    world: &World,
    registry: &NodeComponentRegistry,
    entity: Entity,
    node_id: Uuid,
    components: &acacia_binary::Table,
    scripts: &acacia_binary::Table,
) -> Result<SerializedReferenceTable, NodeError> {
    let Some(table) = world.get_component::<ScriptReferenceTable>(entity) else {
        return Ok(SerializedReferenceTable::new());
    };
    if table.entity() != Some(entity) {
        return Err(NodeError::ReferenceTable {
            node: node_id,
            message: format!(
                "table owner {} is bound to {:?}, not entity {:?}",
                table.owner().get(),
                table.entity(),
                entity
            ),
        });
    }
    if table.is_empty() {
        return Ok(SerializedReferenceTable::new());
    }
    let field_map = world
        .get_resource::<FieldMapResource>()
        .ok_or(NodeError::ReferenceFieldMapRequired { node: node_id })?;
    let mark = crate::reference_persistence::mark_reachable_node_references(
        components, scripts, &field_map, registry, &table,
    )
    .map_err(|message| NodeError::ReferenceTable {
        node: node_id,
        message,
    })?;
    let mut serialized = SerializedReferenceTable::new();
    for (rid, entry) in table.iter() {
        if !mark.is_reachable(rid) {
            continue;
        }
        let (type_id, payload) = table
            .schema()
            .canonicalize_reference_payload(
                entry.concrete_type_id(),
                &ReferencePayload::new(entry.fixed().to_vec(), entry.dynamic().clone()),
            )
            .map_err(|error| NodeError::ReferenceTable {
                node: node_id,
                message: error.to_string(),
            })?;
        let serialized_entry = crate::file::SerializedReferenceEntry::new(
            type_id,
            payload.fixed().to_vec(),
            payload.dynamic().clone(),
        )
        .map_err(|message| NodeError::ReferenceTable {
            node: node_id,
            message,
        })?;
        serialized
            .insert(rid.get(), serialized_entry)
            .map_err(|message| NodeError::ReferenceTable {
                node: node_id,
                message,
            })?;
    }
    Ok(serialized)
}

#[cfg(feature = "managed-scripting")]
pub(super) fn pending_script_storage_error(
    node: Uuid,
    script: &str,
    strict_reference_graph: bool,
    message: String,
) -> NodeError {
    if strict_reference_graph {
        NodeError::ReferenceTable { node, message }
    } else {
        NodeError::ScriptStorage {
            node,
            script: script.to_string(),
            message,
        }
    }
}
