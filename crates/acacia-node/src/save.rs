use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use acacia_core::Entity;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::Name;
use acacia_ecs::transform2d::LocalTransform2D;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::World;
#[cfg(feature = "scripting")]
use acacia_scripting_core::field_map::{
    blob_to_toml, canonicalize_authored_script_table, dynamic_binary_to_toml,
    dynamic_toml_to_binary, AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
    FieldMapResource, DYNAMIC_TAG_AGGREGATE,
};
#[cfg(feature = "scripting")]
use acacia_scripting_core::script_type_map::ScriptTypeMap;
#[cfg(feature = "scripting")]
use acacia_scripting_core::{
    ManagedScriptStore, PendingScriptFieldOrigin, PendingScriptFields, ReferencePayload,
    ScriptReferenceTable,
};
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{
    component_storage_key, encode_component_payload, NodeData, NodeFile, NodeHeader, NodeSettings,
    SerializedReferenceTable, Transform2DData, Transform3DData,
};
#[cfg(feature = "scripting")]
use crate::file::{set_script_table_enabled, SCRIPT_METADATA_TABLE};
use crate::instance::NodeInstance;
use crate::plugin::{node_dimension, NodeDimension};
use crate::registry::NodeComponentRegistry;

/// The node-file `format_version` the serializer emits. v1 is the strict
/// authored format: every node carries an explicit `dimension` key and at most
/// one transform table.
const SAVE_FORMAT_VERSION: u32 = 1;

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
        format_version: SAVE_FORMAT_VERSION,
        settings: NodeSettings::default(),
    };

    let entity_set: HashSet<Entity> = entities.iter().copied().collect();
    let root_count = count_roots(world, entities, &entity_set);
    let valid_root_count = match root_policy {
        RootCountPolicy::ExactlyOne => root_count == 1,
        RootCountPolicy::OneOrMore => root_count >= 1,
    };
    if !valid_root_count {
        return Err(NodeError::InvalidRootCount(root_count));
    }

    let mut nodes = Vec::with_capacity(entities.len());

    for &entity in entities {
        let uuid = world
            .get_entity_id(entity)
            .ok_or_else(|| missing_entity_uuid_error(entity))?;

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
        let lt2d = world.get_component::<LocalTransform2D>(entity).copied();
        let lt3d = world.get_component::<LocalTransform3D>(entity).copied();
        let dimension = node_dimension(world, entity)
            .ok_or_else(|| missing_dimension_marker_error(uuid, &name))?;
        let (transform_3d_data, transform_2d_data) = match dimension {
            NodeDimension::General => {
                if lt3d.is_some() || lt2d.is_some() {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked General but carries a transform component",
                    ));
                }
                (None, None)
            }
            NodeDimension::D2 => match (lt2d, lt3d) {
                (Some(lt2), None) => (
                    None,
                    Some(Transform2DData {
                        position: [lt2.position.x, lt2.position.y],
                        rotation: lt2.rotation,
                        scale: [lt2.scale.x, lt2.scale.y],
                    }),
                ),
                (None, _) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 2D but has no LocalTransform2D component",
                    ))
                }
                (Some(_), Some(_)) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 2D but also carries a LocalTransform3D component",
                    ))
                }
            },
            NodeDimension::D3 => match (lt3d, lt2d) {
                (Some(lt), None) => (
                    Some(Transform3DData {
                        position: [lt.position.x, lt.position.y, lt.position.z],
                        rotation: [lt.rotation.x, lt.rotation.y, lt.rotation.z, lt.rotation.w],
                        scale: [lt.scale.x, lt.scale.y, lt.scale.z],
                    }),
                    None,
                ),
                (None, _) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 3D but has no LocalTransform3D component",
                    ))
                }
                (Some(_), Some(_)) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 3D but also carries a LocalTransform2D component",
                    ))
                }
            },
        };

        let parent_uuid = match world
            .get_component::<Parent>(entity)
            .filter(|p| entity_set.contains(&p.0))
        {
            Some(parent) => Some(
                world
                    .get_entity_id(parent.0)
                    .ok_or_else(|| missing_parent_uuid_error(entity, parent.0))?,
            ),
            None => None,
        };

        let order = derive_sibling_order(world, entity);

        let mut components = toml::Table::new();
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
            if let Some(value) = (descriptor.serialize_fn)(world, entity) {
                let payload = encode_component_payload(&descriptor.component_descriptor, value)
                    .map_err(|message| NodeError::ComponentDeserialize {
                        component: descriptor.name.to_string(),
                        message,
                    })?;
                components.insert(component_storage_key(descriptor.descriptor.id), payload);
            }
        }

        #[cfg(feature = "scripting")]
        let scripts = collect_script_tables(world, entity, uuid)?;
        // Without the `scripting` feature no managed-script state can exist in
        // the world (the staging component types are not even linked), so the
        // serialized `scripts` table is exactly empty.
        #[cfg(not(feature = "scripting"))]
        let scripts = toml::Table::new();

        #[cfg(feature = "scripting")]
        let refs = collect_reference_table(world, registry, entity, uuid, &components, &scripts)?;
        #[cfg(not(feature = "scripting"))]
        let refs = SerializedReferenceTable::new();

        // Persist node instance data if the entity is a node instance root.
        let instance = world
            .get_component::<NodeInstance>(entity)
            .map(|inst| inst.source_path.clone());

        nodes.push(NodeData {
            id: uuid,
            name,
            order,
            parent: parent_uuid,
            // Authoritative dimension key, taken from the marker. Emitted on
            // every node in strict v1 files.
            dimension: Some(dimension.as_serialized_key().to_string()),
            transform_3d: transform_3d_data,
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

#[cfg(feature = "scripting")]
fn collect_reference_table(
    world: &World,
    registry: &NodeComponentRegistry,
    entity: Entity,
    node_id: Uuid,
    components: &toml::Table,
    scripts: &toml::Table,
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
        components, scripts, field_map, registry, table,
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

#[cfg(feature = "scripting")]
fn pending_script_storage_error(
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

#[cfg(feature = "scripting")]
pub(crate) fn collect_script_tables(
    world: &World,
    entity: Entity,
    node_id: Uuid,
) -> Result<toml::Table, NodeError> {
    let mut scripts = toml::Table::new();
    let strict_reference_graph = world
        .get_component::<ScriptReferenceTable>(entity)
        .is_some_and(|table| !table.is_empty());

    if let Some(store) = world.get_resource::<ManagedScriptStore>() {
        for (script_type_id, script) in store.scripts_for_entity(entity) {
            let script_label = format!("{:#018x}", script_type_id.0);
            let stm =
                world
                    .get_resource::<ScriptTypeMap>()
                    .ok_or_else(|| NodeError::ScriptStorage {
                        node: node_id,
                        script: script_label.clone(),
                        message: "the managed script type registry is absent".to_string(),
                    })?;
            let script_name =
                stm.type_name(script_type_id)
                    .ok_or_else(|| NodeError::ScriptStorage {
                        node: node_id,
                        script: script_label.clone(),
                        message: "the live store entry is not registered".to_string(),
                    })?;
            let field_map = world.get_resource::<FieldMapResource>().ok_or_else(|| {
                NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message: "the authoritative field map is absent".to_string(),
                }
            })?;
            let entry =
                field_map
                    .get_by_id(script_type_id.0)
                    .ok_or_else(|| NodeError::ScriptStorage {
                        node: node_id,
                        script: script_name.to_string(),
                        message: "the authoritative field-map layout is absent".to_string(),
                    })?;
            let info = stm
                .get(script_type_id)
                .expect("registered script type has metadata");
            let packet_layout = field_map
                .script_packet_layout_id(script_type_id.0)
                .map_err(|message| NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message: format!("the authoritative packet metadata is invalid: {message}"),
                })?;
            let field_map_name_matches = field_map
                .get_by_name(script_name)
                .is_some_and(|named| named.type_id == script_type_id.0);
            let layout_matches = packet_layout == info.layout_fingerprint
                && info.layout_fingerprint == entry.layout_fingerprint
                && info.user_field_size == entry.blob_size as usize
                && info.field_blob_alignment == entry.blob_alignment as usize
                && info.field_blob_size == script.fixed_fields().len()
                && field_map_name_matches;
            if !layout_matches {
                return Err(NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message: "the live fixed-field storage does not match the registered field-map layout"
                        .to_string(),
                });
            }

            let mut fields = blob_to_toml(script.fixed_fields(), &entry.fields);
            let omitted_fixed = entry
                .fields
                .iter()
                .find(|field| !fields.contains_key(&field.name));
            if let Some(field) = omitted_fixed {
                return Err(NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message: format!(
                        "fixed field {:?} could not be encoded from live storage",
                        field.name
                    ),
                });
            }
            if fields.len() != entry.fields.len() {
                return Err(NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message: "the authoritative fixed-field layout contains duplicate field names"
                        .to_string(),
                });
            }
            let dynamic = store
                .dynamic_fields(entity)
                .expect("managed script entity owns dynamic field storage");
            if let Some((unknown, _)) = dynamic
                .iter_script(script_type_id.0)
                .find(|(name, _)| !entry.dynamic_fields.iter().any(|field| field.name == *name))
            {
                return Err(NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message: format!(
                        "stored dynamic field {unknown:?} has no authoritative field-map layout"
                    ),
                });
            }

            for field in &entry.dynamic_fields {
                let Some(value) = dynamic.get(script_type_id.0, &field.name) else {
                    continue;
                };
                let toml_value = dynamic_binary_to_toml(&value.bytes, field).ok_or_else(|| {
                    NodeError::ScriptStorage {
                        node: node_id,
                        script: script_name.to_string(),
                        message: format!(
                            "stored dynamic field {:?} does not match its authoritative layout",
                            field.name
                        ),
                    }
                })?;
                fields.insert(field.name.clone(), toml_value);
            }
            set_script_table_enabled(&mut fields, script.slot().is_enabled());
            if scripts
                .insert(script_name.to_string(), toml::Value::Table(fields))
                .is_some()
            {
                return Err(NodeError::ScriptStorage {
                    node: node_id,
                    script: script_name.to_string(),
                    message:
                        "multiple live store entries resolve to the same canonical script name"
                            .to_string(),
                });
            }
        }
    }

    if let Some(pending) = world.get_component::<PendingScriptFields>(entity) {
        let field_map = world.get_resource::<FieldMapResource>();
        let mut pending_entries = pending.scripts.iter().collect::<Vec<_>>();
        pending_entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        let mut canonical_sources = HashMap::<String, String>::new();
        for (authored_name, blob) in pending_entries {
            let pending_enabled = pending.is_enabled(authored_name).unwrap_or(true);
            let script_name = field_map
                .and_then(|map| map.canonical_name_for_authored(authored_name))
                .unwrap_or(authored_name);
            if let Some(previous) =
                canonical_sources.insert(script_name.to_owned(), authored_name.clone())
            {
                return Err(NodeError::ScriptFieldAlias {
                    script: script_name.to_owned(),
                    message: format!(
                        "script type appears more than once through canonical and historical names {previous:?} and {authored_name:?}"
                    ),
                });
            }

            if matches!(
                pending.origin(authored_name),
                Some(
                    PendingScriptFieldOrigin::MaterializedBlob
                        | PendingScriptFieldOrigin::ExistingNativeStorage
                )
            ) {
                if scripts.contains_key(script_name) {
                    continue;
                }
                let Some(entry) =
                    field_map.and_then(|field_map| field_map.get_by_name(script_name))
                else {
                    return Err(pending_script_storage_error(
                        node_id,
                        script_name,
                        strict_reference_graph,
                        format!(
                            "pending script owner {script_name:?} has no authoritative field-map layout; reference reachability is unknown"
                        ),
                    ));
                };
                if blob.len() != entry.blob_size as usize {
                    return Err(pending_script_storage_error(
                        node_id,
                        script_name,
                        strict_reference_graph,
                        format!(
                            "pending script owner {script_name:?} has {} fixed bytes; authoritative layout requires {}",
                            blob.len(), entry.blob_size
                        ),
                    ));
                }
                let mut fields = blob_to_toml(blob, &entry.fields);
                if let Some(field) = entry
                    .fields
                    .iter()
                    .find(|field| !fields.contains_key(&field.name))
                {
                    return Err(pending_script_storage_error(
                        node_id,
                        script_name,
                        strict_reference_graph,
                        format!(
                            "fixed field {:?} could not be encoded from pending storage",
                            field.name
                        ),
                    ));
                }
                if fields.len() != entry.fields.len() {
                    return Err(pending_script_storage_error(
                        node_id,
                        script_name,
                        strict_reference_graph,
                        "the authoritative fixed-field layout contains duplicate field names"
                            .to_string(),
                    ));
                }
                if let Some(dynamic) = world
                    .get_resource::<ManagedScriptStore>()
                    .and_then(|store| store.dynamic_fields(entity))
                {
                    if let Some((unknown, _)) =
                        dynamic.iter_script(entry.type_id).find(|(name, _)| {
                            !entry.dynamic_fields.iter().any(|field| field.name == *name)
                        })
                    {
                        return Err(pending_script_storage_error(
                            node_id,
                            script_name,
                            strict_reference_graph,
                            format!(
                                "stored dynamic field {unknown:?} has no authoritative field-map layout"
                            ),
                        ));
                    }
                    for field in &entry.dynamic_fields {
                        let Some(value) = dynamic.get(entry.type_id, &field.name) else {
                            continue;
                        };
                        let value = dynamic_binary_to_toml(&value.bytes, field).ok_or_else(|| {
                            pending_script_storage_error(
                                node_id,
                                script_name,
                                strict_reference_graph,
                                format!(
                                    "stored dynamic field {:?} does not match its authoritative layout",
                                    field.name
                                ),
                            )
                        })?;
                        fields.insert(field.name.clone(), value);
                    }
                }
                set_script_table_enabled(&mut fields, pending_enabled);
                scripts.insert(script_name.to_owned(), toml::Value::Table(fields));
                continue;
            }
            let mut value = if crate::node_instance::is_native_script_name(script_name) {
                // Native (Rust) fields are staged as compact TLV; decode them
                // back to a table rather than parsing TOML text.
                let table = acacia_scripting_core::field_tlv::decode_to_toml_table(blob).map_err(
                    |error| {
                        pending_script_storage_error(
                            node_id,
                            script_name,
                            strict_reference_graph,
                            format!(
                                "pending native script owner {script_name:?} has an undecodable field payload: {error}"
                            ),
                        )
                    },
                )?;
                toml::Value::Table(table)
            } else {
                let toml_str = std::str::from_utf8(blob).map_err(|error| {
                    pending_script_storage_error(
                        node_id,
                        script_name,
                        strict_reference_graph,
                        format!("pending script owner {script_name:?} is not valid UTF-8: {error}"),
                    )
                })?;
                toml::from_str::<toml::Value>(toml_str).map_err(|error| {
                    pending_script_storage_error(
                        node_id,
                        script_name,
                        strict_reference_graph,
                        format!("pending script owner {script_name:?} has invalid TOML: {error}"),
                    )
                })?
            };
            let enabled = pending_enabled
                && value
                    .as_table()
                    .map(crate::file::script_table_enabled)
                    .unwrap_or(true);
            let entry = field_map.and_then(|field_map| field_map.get_by_name(script_name));
            if let (Some(entry), Some(table)) = (entry, value.as_table()) {
                let normalized =
                    canonicalize_authored_script_table(table, entry).map_err(|message| {
                        NodeError::ScriptFieldAlias {
                            script: script_name.to_owned(),
                            message,
                        }
                    })?;
                value = toml::Value::Table(normalized);
            }
            if let Some(active) = scripts.get_mut(script_name) {
                if let (Some(active), Some(authored)) = (active.as_table_mut(), value.as_table()) {
                    match entry {
                        Some(entry) => merge_active_authored_script_table(active, authored, entry),
                        None => merge_unknown_table_entries(active, authored),
                    }
                }
                continue;
            }
            if let Some(table) = value.as_table_mut() {
                set_script_table_enabled(table, enabled);
            }
            scripts.insert(script_name.to_owned(), value);
        }
    }

    Ok(scripts)
}

#[cfg(feature = "scripting")]
fn merge_active_authored_script_table(
    live: &mut toml::Table,
    authored: &toml::Table,
    entry: &FieldBlobEntry,
) {
    for field in &entry.dynamic_fields {
        let (Some(live_value), Some(authored_value)) =
            (live.get_mut(&field.name), authored.get(&field.name))
        else {
            continue;
        };
        merge_dynamic_authored_value(live_value, authored_value, field);
    }

    for (name, value) in authored {
        if name == SCRIPT_METADATA_TABLE {
            continue;
        }
        let recognized = entry.fields.iter().any(|field| field.name == name.as_str())
            || entry
                .dynamic_fields
                .iter()
                .any(|field| field.name == name.as_str());
        if !recognized {
            live.entry(name.clone()).or_insert_with(|| value.clone());
        }
    }
}

#[cfg(feature = "scripting")]
fn merge_unknown_table_entries(live: &mut toml::Table, authored: &toml::Table) {
    for (name, value) in authored {
        if name == SCRIPT_METADATA_TABLE {
            continue;
        }
        live.entry(name.clone()).or_insert_with(|| value.clone());
    }
}

#[cfg(feature = "scripting")]
fn merge_dynamic_authored_value(
    live: &mut toml::Value,
    authored: &toml::Value,
    field: &DynamicFieldEntry,
) {
    match field.kind {
        DynamicFieldKind::Scalar => {
            merge_dynamic_role_unknowns(live, authored, field.value_tag, &field.value_layout)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            let (Some(live_items), Some(authored_items)) =
                (live.as_array_mut(), authored.as_array())
            else {
                return;
            };
            for (live_item, authored_item) in live_items.iter_mut().zip(authored_items) {
                merge_dynamic_role_unknowns(
                    live_item,
                    authored_item,
                    field.element_tag,
                    &field.element_layout,
                );
            }
        }
        DynamicFieldKind::Dictionary => merge_dictionary_authored_value(live, authored, field),
        DynamicFieldKind::Set => merge_set_authored_value(live, authored, field),
    }
}

#[cfg(feature = "scripting")]
fn merge_set_authored_value(
    live: &mut toml::Value,
    authored: &toml::Value,
    field: &DynamicFieldEntry,
) {
    let (Some(live_items), Some(authored_items)) = (live.as_array_mut(), authored.as_array())
    else {
        return;
    };
    let authored_identities = authored_items
        .iter()
        .map(|item| dynamic_role_identity(item, field.element_tag, &field.element_layout))
        .collect::<Vec<_>>();
    let mut used = vec![false; authored_items.len()];

    for live_item in live_items {
        let Some(live_identity) =
            dynamic_role_identity(live_item, field.element_tag, &field.element_layout)
        else {
            continue;
        };
        let Some(index) = authored_identities
            .iter()
            .enumerate()
            .find_map(|(index, identity)| {
                (!used[index] && identity.as_ref() == Some(&live_identity)).then_some(index)
            })
        else {
            continue;
        };
        used[index] = true;
        merge_dynamic_role_unknowns(
            live_item,
            &authored_items[index],
            field.element_tag,
            &field.element_layout,
        );
    }
}

#[cfg(feature = "scripting")]
fn merge_dictionary_authored_value(
    live: &mut toml::Value,
    authored: &toml::Value,
    field: &DynamicFieldEntry,
) {
    let (Some(live_rows), Some(authored_rows)) = (live.as_array_mut(), authored.as_array()) else {
        return;
    };
    let authored_identities = authored_rows
        .iter()
        .map(|row| {
            dictionary_row_parts(row)
                .and_then(|(key, _)| dynamic_role_identity(key, field.key_tag, &field.key_layout))
        })
        .collect::<Vec<_>>();
    let mut used = vec![false; authored_rows.len()];

    for live_row in live_rows.iter_mut() {
        let Some((live_key, _)) = dictionary_row_parts(live_row) else {
            continue;
        };
        let Some(live_identity) = dynamic_role_identity(live_key, field.key_tag, &field.key_layout)
        else {
            continue;
        };
        let Some(index) =
            authored_identities
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, identity)| {
                    (!used[index] && identity.as_ref() == Some(&live_identity)).then_some(index)
                })
        else {
            continue;
        };
        used[index] = true;
        merge_dictionary_row_unknowns(live_row, &authored_rows[index], field);
    }
}

#[cfg(feature = "scripting")]
fn dictionary_row_parts(row: &toml::Value) -> Option<(&toml::Value, &toml::Value)> {
    let row = row.as_table()?;
    Some((row.get("Key")?, row.get("Value")?))
}

#[cfg(feature = "scripting")]
fn merge_dictionary_row_unknowns(
    live: &mut toml::Value,
    authored: &toml::Value,
    field: &DynamicFieldEntry,
) {
    let Some(live_row) = live.as_table_mut() else {
        return;
    };
    let Some((authored_key, authored_value)) = dictionary_row_parts(authored) else {
        return;
    };

    if let Some(live_key) = live_row.get_mut("Key") {
        merge_dynamic_role_unknowns(live_key, authored_key, field.key_tag, &field.key_layout);
    }
    if let Some(live_value) = live_row.get_mut("Value") {
        merge_dynamic_role_unknowns(
            live_value,
            authored_value,
            field.value_tag,
            &field.value_layout,
        );
    }

    if let Some(authored_row) = authored.as_table() {
        for (name, value) in authored_row {
            if name != "Key" && name != "Value" {
                live_row
                    .entry(name.clone())
                    .or_insert_with(|| value.clone());
            }
        }
    }
}

#[cfg(feature = "scripting")]
fn merge_dynamic_role_unknowns(
    live: &mut toml::Value,
    authored: &toml::Value,
    tag: u8,
    layout: &[AggregateLeaf],
) {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return;
    }
    let (Some(live), Some(authored)) = (live.as_table_mut(), authored.as_table()) else {
        return;
    };
    for (name, value) in authored {
        if !layout.iter().any(|leaf| leaf.path == name.as_str()) {
            live.entry(name.clone()).or_insert_with(|| value.clone());
        }
    }
}

#[cfg(feature = "scripting")]
fn dynamic_role_identity(
    value: &toml::Value,
    tag: u8,
    layout: &[AggregateLeaf],
) -> Option<Vec<u8>> {
    let projected;
    let value = if tag == DYNAMIC_TAG_AGGREGATE {
        projected = project_dynamic_aggregate(value, layout)?;
        &projected
    } else {
        value
    };
    dynamic_toml_to_binary(
        value,
        &DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: tag,
            name: String::new(),
            aliases: Vec::new(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: layout.to_vec(),
        },
    )
}

#[cfg(feature = "scripting")]
fn project_dynamic_aggregate(value: &toml::Value, layout: &[AggregateLeaf]) -> Option<toml::Value> {
    let table = value.as_table()?;
    let mut projected = toml::Table::new();
    for leaf in layout {
        projected.insert(
            leaf.path.clone(),
            aggregate_leaf_value(table, &leaf.path)?.clone(),
        );
    }
    Some(toml::Value::Table(projected))
}

#[cfg(feature = "scripting")]
fn aggregate_leaf_value<'a>(table: &'a toml::Table, path: &str) -> Option<&'a toml::Value> {
    if let Some(value) = table.get(path) {
        return Some(value);
    }
    let mut segments = path.split('.');
    let mut value = table.get(segments.next()?)?;
    for segment in segments {
        value = value.as_table()?.get(segment)?;
    }
    Some(value)
}

/// Sort nodes in BFS order: roots first, then their children, etc.
/// Siblings are ordered by the `order` field.
fn topological_sort_nodes(mut nodes: Vec<NodeData>) -> Vec<NodeData> {
    let uuid_set: std::collections::HashSet<Uuid> = nodes.iter().map(|n| n.id).collect();
    let mut children_map: HashMap<Uuid, Vec<usize>> = HashMap::new();
    let mut root_indices: Vec<usize> = Vec::new();

    for (i, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent_uuid) if uuid_set.contains(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(i);
            }
            _ => {
                root_indices.push(i);
            }
        }
    }

    // Sort roots and children groups by order field.
    root_indices.sort_by_key(|&i| nodes[i].order);
    for children in children_map.values_mut() {
        children.sort_by_key(|&i| nodes[i].order);
    }

    // BFS traversal.
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    let mut queue = std::collections::VecDeque::new();
    for &i in &root_indices {
        queue.push_back(i);
    }
    while let Some(i) = queue.pop_front() {
        order.push(i);
        if let Some(children) = children_map.get(&nodes[i].id) {
            for &ci in children {
                queue.push_back(ci);
            }
        }
    }

    // Reorder nodes by the BFS ordering. Handle any nodes not reached by BFS
    // (shouldn't happen, but be safe).
    let mut visited = vec![false; nodes.len()];
    let mut result = Vec::with_capacity(nodes.len());
    for &i in &order {
        visited[i] = true;
    }

    // We need to extract nodes by index without borrowing issues.
    // Replace nodes with dummies and collect in order.
    let mut indexed: Vec<Option<NodeData>> = nodes.drain(..).map(Some).collect();
    for &i in &order {
        if let Some(node) = indexed[i].take() {
            result.push(node);
        }
    }
    // Append any unvisited nodes (safety net).
    for node in indexed.into_iter().flatten() {
        result.push(node);
    }

    result
}

fn count_roots(world: &World, entities: &[Entity], entity_set: &HashSet<Entity>) -> usize {
    entities
        .iter()
        .filter(|&&entity| {
            world
                .get_component::<Parent>(entity)
                .is_none_or(|parent| !entity_set.contains(&parent.0))
        })
        .count()
}

fn missing_entity_uuid_error(entity: Entity) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "EntityId".to_string(),
        message: format!("entity {entity:?} must have a UUID assigned before saving"),
    }
}

/// The entity carries no authoritative `NodeDimension` marker, so its kind is
/// unknown and it cannot be serialized.
fn missing_dimension_marker_error(uuid: Uuid, name: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: "has no NodeDimension marker (every node must be marked General, 2D, or 3D)"
            .to_string(),
    }
}

/// The entity's authoritative `NodeDimension` marker disagrees with its
/// transform component set; `detail` names the specific contradiction.
fn marker_component_mismatch(uuid: Uuid, name: &str, detail: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: detail.to_string(),
    }
}

fn missing_parent_uuid_error(entity: Entity, parent: Entity) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "Parent".to_string(),
        message: format!(
            "entity {entity:?} has included parent {parent:?} without a UUID assigned"
        ),
    }
}

/// Derive sibling order from position in parent's Children list.
fn derive_sibling_order(world: &World, entity: Entity) -> i32 {
    let parent = match world.get_component::<Parent>(entity) {
        Some(p) => p.0,
        None => return 0,
    };

    let children = match world.get_component::<Children>(parent) {
        Some(c) => &c.0,
        None => return 0,
    };

    children
        .iter()
        .position(|&e| e == entity)
        .map(|i| (i as i32) * 10)
        .unwrap_or(0)
}

/// Serialize a `NodeFile` to a TOML string.
///
/// Float values are cleaned up to avoid f32 precision noise in the output
/// (e.g. `0.3` instead of `0.30000001192092896`).
pub fn to_toml_string(tree: &NodeFile) -> Result<String, NodeError> {
    let s = toml::to_string_pretty(tree)?;
    Ok(clean_f32_floats_in_toml(&s))
}

/// Replace f64 float literals in a TOML string that look like imprecise f32
/// representations with their clean minimal form.  Operates on the serialized
/// text so the original section ordering is preserved.
fn clean_f32_floats_in_toml(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    let mut string_delimiter = 0u8;
    let mut triple_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        if in_string {
            result.push(bytes[i] as char);

            if string_delimiter == b'"' && !triple_string {
                if escaped {
                    escaped = false;
                } else if bytes[i] == b'\\' {
                    escaped = true;
                } else if bytes[i] == b'"' {
                    in_string = false;
                }
                i += 1;
                continue;
            }

            if triple_string {
                if i + 2 < bytes.len()
                    && bytes[i] == string_delimiter
                    && bytes[i + 1] == string_delimiter
                    && bytes[i + 2] == string_delimiter
                {
                    result.push(bytes[i + 1] as char);
                    result.push(bytes[i + 2] as char);
                    i += 3;
                    in_string = false;
                    triple_string = false;
                    continue;
                }
            } else if bytes[i] == string_delimiter {
                in_string = false;
            }

            i += 1;
            continue;
        }

        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_string = true;
            string_delimiter = bytes[i];
            triple_string =
                i + 2 < bytes.len() && bytes[i + 1] == bytes[i] && bytes[i + 2] == bytes[i];
            if triple_string {
                result.push(bytes[i] as char);
                result.push(bytes[i + 1] as char);
                result.push(bytes[i + 2] as char);
                i += 3;
            } else {
                result.push(bytes[i] as char);
                i += 1;
            }
            escaped = false;
            continue;
        }

        // Look for the start of a float literal: optional minus, then digit.
        let start = i;
        let mut j = i;

        // Optional leading minus.
        if j < bytes.len() && bytes[j] == b'-' {
            j += 1;
        }

        // Need at least one digit, a dot, and digits after the dot.
        let digit_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == digit_start || j >= bytes.len() || bytes[j] != b'.' {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }
        j += 1; // skip dot
        let frac_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        let frac_digits = j - frac_start;

        // Only clean floats with 8+ fractional digits (f32->f64 noise signal).
        if frac_digits < 8 {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }

        // Make sure the preceding char isn't a letter/underscore (not a float).
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }

        let token = &input[start..j];
        if let Ok(f) = token.parse::<f64>() {
            let as_f32 = f as f32;
            if (as_f32 as f64 - f).abs() <= f64::EPSILON * f.abs().max(1.0) {
                result.push_str(&format!("{as_f32}"));
                i = j;
                continue;
            }
        }
        result.push(bytes[i] as char);
        i += 1;
    }

    result
}

/// Write a node file atomically (temp file + rename).
pub fn write_node_file(path: &Path, tree: &NodeFile) -> Result<(), NodeError> {
    let content = to_toml_string(tree)?;
    let temp_path = path.with_extension("acacia.tmp");
    fs::write(&temp_path, &content)?;
    fs::rename(&temp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::NodeComponentRegistry;
    use acacia_api_desc::{FieldDescriptor, FieldType};
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform2d::LocalTransform2D;
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_ecs::World;
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::field_map::{
        dynamic_toml_to_binary, AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
        FieldEntry, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING,
        FIELD_TAG_REFERENCE_RID,
    };
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::{
        DynamicFieldValue, DynamicScriptFields, FfiEntity, GCHandle, ManagedScriptEntry,
        ManagedScriptStore, ScriptSlot,
    };
    use glam::{Quat, Vec2, Vec3};
    use serde::{Deserialize, Serialize};
    use uuid::Uuid;

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct Speed {
        value: f32,
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<NodeDimension>("NodeDimension");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<Speed>("Speed");
        world
    }

    #[cfg(feature = "scripting")]
    fn canonical_field_blob(entry: FieldBlobEntry) -> FieldBlobEntry {
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(entry).unwrap()
    }

    #[cfg(feature = "scripting")]
    fn insert_managed_script(
        world: &mut World,
        entity: Entity,
        script_type_id: ScriptTypeId,
        fixed_fields: Vec<u8>,
        dynamic_fields: DynamicScriptFields,
    ) {
        if world.get_resource::<ManagedScriptStore>().is_none() {
            world.insert_resource(ManagedScriptStore::new());
        }
        let fixed_size = fixed_fields.len();
        let slot = ScriptSlot::new(GCHandle(1), FfiEntity::from(entity).0, CallbackMask::ALL);
        let store = world.resource_mut::<ManagedScriptStore>();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(slot, fixed_fields),
                fixed_size,
            )
            .unwrap();
        *store.dynamic_fields_mut(entity).unwrap() = dynamic_fields;
    }

    /// Spawn a 3D node: stamps the authoritative `NodeDimension::D3` marker and
    /// the matching `LocalTransform3D`, mirroring `create_node` for tests that
    /// need a specific transform.
    fn spawn_3d(world: &mut World, transform: LocalTransform3D) -> Entity {
        let entity = world.spawn();
        world.add_component(entity, NodeDimension::D3);
        world.add_component(entity, transform);
        entity
    }

    #[cfg(feature = "scripting")]
    fn aggregate_value(known_name: &str, known_value: i64) -> toml::Value {
        toml::Value::Table(toml::Table::from_iter([(
            known_name.to_string(),
            toml::Value::Integer(known_value),
        )]))
    }

    #[cfg(feature = "scripting")]
    fn aggregate_value_with_unknown(
        known_name: &str,
        known_value: i64,
        unknown_value: &str,
    ) -> toml::Value {
        let mut value = aggregate_value(known_name, known_value)
            .as_table()
            .cloned()
            .unwrap();
        value.insert(
            "Future".to_string(),
            toml::Value::Table(toml::Table::from_iter([(
                "Label".to_string(),
                toml::Value::String(unknown_value.to_string()),
            )])),
        );
        toml::Value::Table(value)
    }

    #[cfg(feature = "scripting")]
    fn dictionary_row(key: i64, value: toml::Value) -> toml::Value {
        toml::Value::Table(toml::Table::from_iter([
            ("Key".to_string(), toml::Value::Integer(key)),
            ("Value".to_string(), value),
        ]))
    }

    #[cfg(feature = "scripting")]
    fn aggregate_layout(path: &str) -> Vec<AggregateLeaf> {
        vec![AggregateLeaf {
            path: path.to_string(),
            tag: DYNAMIC_TAG_I32,
            aliases: vec![],
        }]
    }

    #[cfg(feature = "scripting")]
    fn dynamic_field(kind: DynamicFieldKind, name: &str) -> DynamicFieldEntry {
        DynamicFieldEntry {
            replication: Default::default(),
            kind,
            element_tag: 0,
            key_tag: 0,
            value_tag: 0,
            name: name.to_string(),
            aliases: vec![],
            element_layout: vec![],
            key_layout: vec![],
            value_layout: vec![],
        }
    }

    #[cfg(feature = "scripting")]
    fn save_active_dynamic_script(
        fields: Vec<DynamicFieldEntry>,
        live: toml::Table,
        authored: toml::Table,
    ) -> toml::Table {
        let mut world = setup_world();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let script_type_id = ScriptTypeId(0xD1A0_0001);
        let field_entry = canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id: script_type_id.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: fields.clone(),
            default_blob: vec![],
            dynamic_defaults: vec![],
        });
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "DynamicScript".to_string(),
            field_entry.layout_fingerprint,
            CallbackMask::ALL,
        );
        world.insert_resource(script_types);

        let mut dynamic = DynamicScriptFields::default();
        for field in &fields {
            let Some(value) = live.get(&field.name) else {
                continue;
            };
            let bytes = dynamic_toml_to_binary(value, field).unwrap();
            dynamic.set(
                script_type_id.0,
                field.name.clone(),
                DynamicFieldValue::binary(bytes),
            );
        }
        let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
        field_map.register_name("DynamicScript".to_string(), script_type_id.0);
        world.insert_resource(field_map);
        insert_managed_script(&mut world, entity, script_type_id, Vec::new(), dynamic);

        let mut pending = PendingScriptFields::default();
        pending.insert_authored(
            "DynamicScript".to_string(),
            toml::to_string(&authored).unwrap().into_bytes(),
        );
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        save_node(
            &world,
            &NodeComponentRegistry::new(),
            Uuid::new_v4(),
            "Dynamic",
            &[entity],
        )
        .unwrap()
        .nodes
        .remove(0)
        .scripts
        .remove("DynamicScript")
        .unwrap()
        .as_table()
        .unwrap()
        .clone()
    }

    #[test]
    fn save_simple_hierarchy() {
        let mut world = setup_world();
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<Speed>(
            "Speed",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );
        let speed_component_key = registry
            .get_by_name("Speed")
            .unwrap()
            .descriptor
            .id
            .to_string();

        let parent = spawn_3d(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let parent_id = world.assign_id(parent);
        world.add_component(parent, Speed { value: 5.0 });

        let child = spawn_3d(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(4.0, 5.0, 6.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let child_id = world.assign_id(child);
        world.set_parent(child, parent);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(
            &world,
            &registry,
            node_file_id,
            "Test Tree",
            &[parent, child],
        )
        .unwrap();

        assert_eq!(tree.nodes.len(), 2);
        assert_eq!(tree.nodes[0].id, parent_id);
        assert_eq!(tree.nodes[1].id, child_id);
        assert_eq!(tree.nodes[1].parent, Some(parent_id));
        assert!(tree.nodes[0].components.contains_key(&speed_component_key));
    }

    #[test]
    fn save_rejects_empty_entity_set() {
        let world = setup_world();
        let registry = NodeComponentRegistry::new();

        let result = save_node(&world, &registry, Uuid::new_v4(), "Empty", &[]);

        assert!(matches!(result, Err(NodeError::InvalidRootCount(0))));
    }

    #[test]
    fn save_rejects_multiple_roots() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let root_a = world.spawn();
        world.assign_id(root_a);
        world.add_component(root_a, LocalTransform3D::default());

        let root_b = world.spawn();
        world.assign_id(root_b);
        world.add_component(root_b, LocalTransform3D::default());

        let result = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "MultiRoot",
            &[root_a, root_b],
        );

        assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
    }

    /// A 3D-marked entity that also carries a `LocalTransform2D` component is a
    /// marker/component disagreement: save refuses it rather than guessing.
    #[test]
    fn save_rejects_entity_with_both_2d_and_3d_transforms() {
        let mut world = setup_world();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        let id = world.assign_id(entity);
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::ZERO,
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        let result = save_node(&world, &registry, Uuid::new_v4(), "Mixed", &[entity]);

        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    #[test]
    fn sibling_order_matches_children_list() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let parent = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(parent);

        let child_a = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(child_a);
        world.set_parent(child_a, parent);

        let child_b = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(child_b);
        world.set_parent(child_b, parent);

        let child_c = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(child_c);
        world.set_parent(child_c, parent);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(
            &world,
            &registry,
            node_file_id,
            "Order Test",
            &[parent, child_a, child_b, child_c],
        )
        .unwrap();

        assert_eq!(tree.nodes[1].order, 0);
        assert_eq!(tree.nodes[2].order, 10);
        assert_eq!(tree.nodes[3].order, 20);
    }

    #[test]
    fn save_produces_valid_toml() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(&world, &registry, node_file_id, "TOML Test", &[entity]).unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.header.name, "TOML Test");
        assert_eq!(parsed.header.format_version, 1);
        assert_eq!(parsed.nodes.len(), 1);
        assert_eq!(parsed.nodes[0].dimension.as_deref(), Some("3d"));
        assert!(parsed.nodes[0].transform_3d.is_some());
        assert!(parsed.nodes[0].transform_2d.is_none());
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_scripts_from_active_managed_script_store() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let script_type_id = ScriptTypeId(0xA11CE);
        let field_entry = canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id: script_type_id.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "New.Speed".to_string(),
                aliases: vec!["Old.Speed".to_string()],
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "label".to_string(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        });
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "EnemyAI".to_string(),
            field_entry.layout_fingerprint,
            CallbackMask::ALL,
        );
        script_types.register_field_blob(script_type_id, 4, 4, 4);
        world.insert_resource(script_types);

        let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
        field_map.register_name("EnemyAI".to_string(), script_type_id.0);
        world.insert_resource(field_map);

        let speed = 2.5f32.to_le_bytes();
        let mut dynamic_fields = DynamicScriptFields::default();
        let mut label = Vec::new();
        label.extend_from_slice(&5i32.to_le_bytes());
        label.extend_from_slice(b"brute");
        dynamic_fields.set(
            script_type_id.0,
            "label".to_string(),
            DynamicFieldValue::binary(label),
        );
        insert_managed_script(
            &mut world,
            entity,
            script_type_id,
            speed.to_vec(),
            dynamic_fields,
        );
        world
            .resource_mut::<ManagedScriptStore>()
            .set_enabled(entity, script_type_id, false)
            .unwrap();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored(
            "EnemyAI".to_string(),
            b"\"Old.Speed\" = 1.0\nUnknown = \"preserved\"\n".to_vec(),
        );
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        let tree = save_node(&world, &registry, Uuid::new_v4(), "ScriptBlob", &[entity]).unwrap();

        let script = tree.nodes[0]
            .scripts
            .get("EnemyAI")
            .and_then(toml::Value::as_table)
            .expect("active script blob should save as a script table");
        assert_eq!(
            script.get("New.Speed").and_then(toml::Value::as_float),
            Some(2.5)
        );
        assert!(!script.contains_key("Old.Speed"));
        assert_eq!(
            script.get("Unknown").and_then(toml::Value::as_str),
            Some("preserved")
        );
        assert_eq!(
            script.get("label").and_then(toml::Value::as_str),
            Some("brute")
        );
        assert!(!crate::file::script_table_enabled(script));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_rejects_live_store_entries_without_authoritative_metadata() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);
        let script_type_id = ScriptTypeId(0xBAD5_7000);
        insert_managed_script(
            &mut world,
            entity,
            script_type_id,
            vec![1, 2, 3, 4],
            DynamicScriptFields::default(),
        );

        let error = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "Missing metadata",
            &[entity],
        )
        .unwrap_err();
        assert!(matches!(error, NodeError::ScriptStorage { .. }));
        assert!(error.to_string().contains("type registry is absent"));

        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "MissingMap".to_string(),
            1,
            CallbackMask::ALL,
        );
        script_types.register_field_blob(script_type_id, 4, 4, 4);
        world.insert_resource(script_types);
        let error = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "Missing field map",
            &[entity],
        )
        .unwrap_err();
        assert!(matches!(error, NodeError::ScriptStorage { .. }));
        assert!(error.to_string().contains("field map is absent"));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_rejects_unencodable_pending_scripts_without_reference_tables() {
        for case in [
            "missing-layout",
            "mismatched-size",
            "invalid-utf8",
            "invalid-toml",
        ] {
            let mut world = setup_world();
            let registry = NodeComponentRegistry::new();
            let entity = spawn_3d(&mut world, LocalTransform3D::default());
            world.assign_id(entity);
            let mut pending = PendingScriptFields::default();

            match case {
                "missing-layout" => {
                    pending.insert_materialized("Game.Pending".to_string(), Vec::new());
                }
                "mismatched-size" => {
                    let type_id = 0xBAD5_7100;
                    let entry = canonical_field_blob(FieldBlobEntry {
                        network_schema_id: 0,
                        type_id,
                        layout_fingerprint: 0,
                        type_aliases: vec![],
                        blob_size: 4,
                        blob_alignment: 4,
                        fields: vec![FieldEntry {
                            replication: Default::default(),
                            type_tag: 0,
                            ecs_offset: 0,
                            name: "Value".to_string(),
                            aliases: vec![],
                        }],
                        dynamic_fields: vec![],
                        default_blob: vec![0; 4],
                        dynamic_defaults: vec![],
                    });
                    let mut field_map = FieldMapResource::from_entries(vec![entry]);
                    field_map.register_name("Game.Pending".to_string(), type_id);
                    world.insert_resource(field_map);
                    pending.insert_materialized("Game.Pending".to_string(), vec![1, 2, 3]);
                }
                "invalid-utf8" => {
                    pending.insert_authored("Game.Pending".to_string(), vec![0xff]);
                }
                "invalid-toml" => {
                    pending.insert_authored(
                        "Game.Pending".to_string(),
                        b"Value = [not valid".to_vec(),
                    );
                }
                _ => unreachable!(),
            }
            PendingScriptFields::register(&mut world);
            world.add_component(entity, pending);

            let error = save_node(
                &world,
                &registry,
                Uuid::new_v4(),
                "Pending failure",
                &[entity],
            )
            .unwrap_err();
            assert!(
                matches!(error, NodeError::ScriptStorage { .. }),
                "{case}: {error}"
            );
        }
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_rejects_invalid_pending_dynamic_payload_without_reference_table() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);
        let pending_type_id = 0xBAD5_7200;
        let carrier_type_id = ScriptTypeId(0xBAD5_7201);
        let pending_entry = canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id: pending_type_id,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: vec![DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Label".to_string(),
                aliases: vec![],
                element_layout: vec![],
                key_layout: vec![],
                value_layout: vec![],
            }],
            default_blob: vec![],
            dynamic_defaults: vec![],
        });
        let carrier_entry = canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id: carrier_type_id.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: vec![],
            default_blob: vec![],
            dynamic_defaults: vec![],
        });
        let carrier_fingerprint = carrier_entry.layout_fingerprint;
        let mut field_map = FieldMapResource::from_entries(vec![pending_entry, carrier_entry]);
        field_map.register_name("Game.Pending".to_string(), pending_type_id);
        field_map.register_name("Game.Carrier".to_string(), carrier_type_id.0);
        world.insert_resource(field_map);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            carrier_type_id,
            "Game.Carrier".to_string(),
            carrier_fingerprint,
            CallbackMask::ALL,
        );
        script_types.register_field_blob(carrier_type_id, 0, 1, 0);
        world.insert_resource(script_types);

        let mut dynamic = DynamicScriptFields::default();
        dynamic.set(
            pending_type_id,
            "Label".to_string(),
            DynamicFieldValue::binary(vec![1, 2, 3]),
        );
        insert_managed_script(&mut world, entity, carrier_type_id, Vec::new(), dynamic);
        let mut pending = PendingScriptFields::default();
        pending.insert_materialized("Game.Pending".to_string(), Vec::new());
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        let error = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "Pending dynamic failure",
            &[entity],
        )
        .unwrap_err();
        assert!(matches!(error, NodeError::ScriptStorage { .. }));
        assert!(error
            .to_string()
            .contains("does not match its authoritative layout"));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_rejects_fixed_fields_that_cannot_be_encoded() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);
        let script_type_id = ScriptTypeId(0xBAD5_7001);
        let field_entry = canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id: script_type_id.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Target".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: vec![],
            default_blob: vec![0; 8],
            dynamic_defaults: vec![],
        });
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "InvalidReferenceOwner".to_string(),
            field_entry.layout_fingerprint,
            CallbackMask::ALL,
        );
        script_types.register_field_blob(script_type_id, 8, 8, 8);
        world.insert_resource(script_types);
        let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
        field_map.register_name("InvalidReferenceOwner".to_string(), script_type_id.0);
        world.insert_resource(field_map);
        insert_managed_script(
            &mut world,
            entity,
            script_type_id,
            u64::MAX.to_le_bytes().to_vec(),
            DynamicScriptFields::default(),
        );

        let error = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "Invalid fixed field",
            &[entity],
        )
        .unwrap_err();
        assert!(matches!(error, NodeError::ScriptStorage { .. }));
        assert!(error
            .to_string()
            .contains("fixed field \"Target\" could not be encoded"));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_active_aggregate_and_list_keep_unknowns_at_live_values_only() {
        let fields = vec![
            DynamicFieldEntry {
                replication: Default::default(),
                value_tag: DYNAMIC_TAG_AGGREGATE,
                value_layout: aggregate_layout("Id"),
                ..dynamic_field(DynamicFieldKind::Scalar, "Profile")
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_tag: DYNAMIC_TAG_AGGREGATE,
                element_layout: aggregate_layout("Id"),
                ..dynamic_field(DynamicFieldKind::List, "Items")
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_tag: DYNAMIC_TAG_AGGREGATE,
                element_layout: aggregate_layout("Id"),
                ..dynamic_field(DynamicFieldKind::List, "Removed")
            },
        ];
        let live = toml::Table::from_iter([
            ("Profile".to_string(), aggregate_value("Id", 20)),
            (
                "Items".to_string(),
                toml::Value::Array(vec![aggregate_value("Id", 2)]),
            ),
        ]);
        let authored = toml::Table::from_iter([
            (
                "Profile".to_string(),
                aggregate_value_with_unknown("Id", 10, "profile"),
            ),
            (
                "Items".to_string(),
                toml::Value::Array(vec![
                    aggregate_value_with_unknown("Id", 1, "first"),
                    aggregate_value_with_unknown("Id", 99, "discarded"),
                ]),
            ),
            (
                "Removed".to_string(),
                toml::Value::Array(vec![aggregate_value_with_unknown("Id", 7, "discarded")]),
            ),
        ]);

        let script = save_active_dynamic_script(fields, live, authored);
        assert_eq!(script["Profile"]["Id"].as_integer(), Some(20));
        assert_eq!(
            script["Profile"]["Future"]["Label"].as_str(),
            Some("profile")
        );
        let items = script["Items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["Id"].as_integer(), Some(2));
        assert_eq!(items[0]["Future"]["Label"].as_str(), Some("first"));
        assert!(!script.contains_key("Removed"));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_active_dictionary_and_set_match_unknowns_by_live_identity() {
        let fields = vec![
            DynamicFieldEntry {
                replication: Default::default(),
                key_tag: DYNAMIC_TAG_I32,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                value_layout: aggregate_layout("Amount"),
                ..dynamic_field(DynamicFieldKind::Dictionary, "Map")
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_tag: DYNAMIC_TAG_AGGREGATE,
                element_layout: aggregate_layout("Id"),
                ..dynamic_field(DynamicFieldKind::Set, "Set")
            },
        ];
        let live = toml::Table::from_iter([
            (
                "Map".to_string(),
                toml::Value::Array(vec![
                    dictionary_row(2, aggregate_value("Amount", 200)),
                    dictionary_row(1, aggregate_value("Amount", 100)),
                    dictionary_row(4, aggregate_value("Amount", 400)),
                ]),
            ),
            (
                "Set".to_string(),
                toml::Value::Array(vec![
                    aggregate_value("Id", 2),
                    aggregate_value("Id", 1),
                    aggregate_value("Id", 4),
                ]),
            ),
        ]);
        let mut row_one =
            dictionary_row(1, aggregate_value_with_unknown("Amount", 10, "value-one"));
        row_one.as_table_mut().unwrap().insert(
            "FutureRow".to_string(),
            toml::Value::String("row-one".to_string()),
        );
        let mut row_two =
            dictionary_row(2, aggregate_value_with_unknown("Amount", 20, "value-two"));
        row_two.as_table_mut().unwrap().insert(
            "FutureRow".to_string(),
            toml::Value::String("row-two".to_string()),
        );
        let authored = toml::Table::from_iter([
            (
                "Map".to_string(),
                toml::Value::Array(vec![
                    row_one,
                    row_two,
                    dictionary_row(3, aggregate_value_with_unknown("Amount", 30, "discarded")),
                ]),
            ),
            (
                "Set".to_string(),
                toml::Value::Array(vec![
                    aggregate_value_with_unknown("Id", 1, "set-one"),
                    aggregate_value_with_unknown("Id", 2, "set-two"),
                    aggregate_value_with_unknown("Id", 3, "discarded"),
                ]),
            ),
        ]);

        let script = save_active_dynamic_script(fields, live, authored);
        let rows = script["Map"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let row_one = rows
            .iter()
            .find(|row| row["Key"].as_integer() == Some(1))
            .unwrap();
        let row_two = rows
            .iter()
            .find(|row| row["Key"].as_integer() == Some(2))
            .unwrap();
        let row_four = rows
            .iter()
            .find(|row| row["Key"].as_integer() == Some(4))
            .unwrap();
        assert_eq!(row_one["Value"]["Amount"].as_integer(), Some(100));
        assert_eq!(
            row_one["Value"]["Future"]["Label"].as_str(),
            Some("value-one")
        );
        assert_eq!(row_one["FutureRow"].as_str(), Some("row-one"));
        assert_eq!(row_two["Value"]["Amount"].as_integer(), Some(200));
        assert_eq!(
            row_two["Value"]["Future"]["Label"].as_str(),
            Some("value-two")
        );
        assert_eq!(row_two["FutureRow"].as_str(), Some("row-two"));
        assert!(row_four["Value"].get("Future").is_none());

        let set = script["Set"].as_array().unwrap();
        assert_eq!(set.len(), 3);
        let set_one = set
            .iter()
            .find(|value| value["Id"].as_integer() == Some(1))
            .unwrap();
        let set_two = set
            .iter()
            .find(|value| value["Id"].as_integer() == Some(2))
            .unwrap();
        let set_four = set
            .iter()
            .find(|value| value["Id"].as_integer() == Some(4))
            .unwrap();
        assert_eq!(set_one["Future"]["Label"].as_str(), Some("set-one"));
        assert_eq!(set_two["Future"]["Label"].as_str(), Some("set-two"));
        assert!(set_four.get("Future").is_none());
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_materialized_clone_before_reattach_decodes_fixed_and_dynamic_fields() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let type_id = 0xC10E_u64;
        let field_entry = canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "label".to_string(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        });
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(type_id),
            "EnemyAI".to_string(),
            field_entry.layout_fingerprint,
            CallbackMask::ALL,
        );
        script_types.register_field_blob(ScriptTypeId(type_id), 4, 4, 4);
        world.insert_resource(script_types);
        let mut field_map = FieldMapResource::from_entries(vec![field_entry]);
        field_map.register_name("EnemyAI".to_string(), type_id);
        world.insert_resource(field_map);

        let mut pending = PendingScriptFields::default();
        pending.insert_materialized("EnemyAI".to_string(), 2.5f32.to_le_bytes().to_vec());
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        let mut dynamic = DynamicScriptFields::default();
        let mut label = 5i32.to_le_bytes().to_vec();
        label.extend_from_slice(b"brute");
        dynamic.set(
            type_id,
            "label".to_string(),
            DynamicFieldValue::binary(label),
        );
        insert_managed_script(
            &mut world,
            entity,
            ScriptTypeId(type_id),
            2.5f32.to_le_bytes().to_vec(),
            dynamic,
        );
        let store = world.resource_mut::<ManagedScriptStore>();
        store
            .set_enabled(entity, ScriptTypeId(type_id), false)
            .unwrap();
        store.neutralize(entity, ScriptTypeId(type_id));

        let tree = save_node(&world, &registry, Uuid::new_v4(), "Clone", &[entity]).unwrap();
        let script = tree.nodes[0].scripts["EnemyAI"].as_table().unwrap();
        assert_eq!(script["speed"].as_float(), Some(2.5));
        assert_eq!(script["label"].as_str(), Some("brute"));
        assert!(!crate::file::script_table_enabled(script));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_canonicalizes_known_pending_aliases_and_preserves_unknown_scripts() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let type_id = 0xA11A5_u64;
        let mut field_map =
            FieldMapResource::from_entries(vec![canonical_field_blob(FieldBlobEntry {
                network_schema_id: 0,
                type_id,
                layout_fingerprint: 0,
                type_aliases: vec![xxhash_rust::xxh64::xxh64(b"OldEnemyAI", 0)],
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: 0,
                    ecs_offset: 0,
                    name: "New.Speed".into(),
                    aliases: vec!["Old.Speed".into()],
                }],
                dynamic_fields: vec![],
                default_blob: vec![0; 4],
                dynamic_defaults: vec![],
            })]);
        field_map.register_name("EnemyAI".into(), type_id);
        world.insert_resource(field_map);

        let mut pending = PendingScriptFields::default();
        pending.insert_authored("OldEnemyAI".into(), b"\"Old.Speed\" = 2.5\n".to_vec());
        pending.insert_authored("Unknown".into(), b"Legacy = 7\n".to_vec());
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        let tree = save_node(&world, &registry, Uuid::new_v4(), "Aliases", &[entity]).unwrap();
        let known = tree.nodes[0].scripts["EnemyAI"].as_table().unwrap();
        assert_eq!(known["New.Speed"].as_float(), Some(2.5));
        assert!(!known.contains_key("Old.Speed"));
        assert!(!tree.nodes[0].scripts.contains_key("OldEnemyAI"));
        assert_eq!(
            tree.nodes[0].scripts["Unknown"]["Legacy"].as_integer(),
            Some(7)
        );

        world
            .get_component_mut::<PendingScriptFields>(entity)
            .unwrap()
            .insert_authored("EnemyAI".into(), b"\"New.Speed\" = 3.5\n".to_vec());
        let error = save_node(&world, &registry, Uuid::new_v4(), "Aliases", &[entity]).unwrap_err();
        assert!(matches!(error, NodeError::ScriptFieldAlias { .. }));
        assert!(error.to_string().contains("OldEnemyAI"));
        assert!(error.to_string().contains("EnemyAI"));
    }

    #[test]
    fn float_cleanup_does_not_rewrite_strings() {
        let input = r#"
value = 0.30000001192092896
name = "0.30000001192092896"
literal = '0.30000001192092896'
multi = """
0.30000001192092896
"""
"#;

        let cleaned = clean_f32_floats_in_toml(input);

        assert!(cleaned.contains("value = 0.3"));
        assert!(cleaned.contains(r#"name = "0.30000001192092896""#));
        assert!(cleaned.contains("literal = '0.30000001192092896'"));
        assert!(cleaned.contains("0.30000001192092896\n\"\"\""));
    }

    #[test]
    fn save_missing_entity_uuid_returns_error() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::default());

        let result = save_node(&world, &registry, Uuid::new_v4(), "Missing UUID", &[entity]);

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, .. }) if component == "EntityId"
        ));
    }

    /// Verify that `write_node_file` leaves no `.acacia.tmp` remnant file
    /// after a successful write, and that the final file contains the expected
    /// TOML content.
    #[test]
    fn atomic_write_no_partial_file() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(&world, &registry, node_file_id, "AtomicWrite", &[entity]).unwrap();

        let dir = std::env::temp_dir();
        let target = dir.join(format!("acacia_test_{}.acacia", node_file_id.as_simple()));
        let tmp = target.with_extension("acacia.tmp");

        write_node_file(&target, &tree).expect("write_node_file must succeed");

        // Temp file must not exist after the atomic rename.
        assert!(
            !tmp.exists(),
            "temporary file {tmp:?} must be removed after atomic write"
        );

        // The target file must exist and contain valid TOML.
        assert!(target.exists(), "target file {target:?} must exist");
        let content = fs::read_to_string(&target).expect("target file must be readable");
        let parsed: NodeFile =
            toml::from_str(&content).expect("target file content must be valid TOML");
        assert_eq!(parsed.header.name, "AtomicWrite");

        let _ = fs::remove_file(&target);
    }

    /// Save a node file to TOML and snapshot the first 512 bytes of its content as
    /// a hex string. This acts as a format regression guard: if the TOML header
    /// structure changes, the snapshot will catch it.
    ///
    /// Note: The header (format_version, node id, etc.) uses a fixed UUID
    /// so the snapshot is deterministic.
    #[test]
    fn binary_header_snapshot() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_specific_id(
            entity,
            Uuid::parse_str("aaaaaaaa-0000-0000-0000-000000000001").unwrap(),
        );

        let fixed_tree_id = Uuid::parse_str("bbbbbbbb-0000-0000-0000-000000000000").unwrap();
        let tree = save_node(
            &world,
            &registry,
            fixed_tree_id,
            "HeaderSnapshot",
            &[entity],
        )
        .unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        let bytes = toml_str.as_bytes();
        let header_bytes = &bytes[..bytes.len().min(512)];
        let hex_header: String = header_bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");

        insta::assert_snapshot!(hex_header);
    }

    /// Saving an entity with no dimension marker is refused: the kind is
    /// unknown, so the serializer cannot decide the `dimension` key or transform.
    #[test]
    fn save_rejects_entity_without_dimension_marker() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        // Spawn a transform-bearing entity WITHOUT a NodeDimension marker.
        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, LocalTransform3D::default());

        let result = save_node(&world, &registry, Uuid::new_v4(), "Unmarked", &[entity]);
        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    /// A General-marked entity that carries a transform component is refused.
    #[test]
    fn save_rejects_general_marker_with_transform() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, NodeDimension::General);
        world.add_component(entity, LocalTransform3D::default());

        let result = save_node(&world, &registry, Uuid::new_v4(), "BadGeneral", &[entity]);
        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    /// A 3D-marked entity missing its `LocalTransform3D` component is refused.
    #[test]
    fn save_rejects_3d_marker_without_transform() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, NodeDimension::D3);

        let result = save_node(&world, &registry, Uuid::new_v4(), "BadD3", &[entity]);
        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    /// A General-marked entity (no transform) saves to a strict node file whose node
    /// carries `dimension = "general"` and neither transform table; loading it
    /// back stamps the General marker and attaches no transform component.
    #[test]
    fn save_general_node_round_trip() {
        let mut world = World::new();
        let registry = NodeComponentRegistry::new();

        let entity = crate::plugin::create_node(&mut world, NodeDimension::General);
        let entity_id = world.assign_id(entity);

        let tree = save_node(&world, &registry, Uuid::new_v4(), "GeneralFile", &[entity]).unwrap();
        assert_eq!(tree.header.format_version, 1);
        assert_eq!(tree.nodes[0].dimension.as_deref(), Some("general"));
        assert!(tree.nodes[0].transform_3d.is_none());
        assert!(tree.nodes[0].transform_2d.is_none());

        let toml_str = to_toml_string(&tree).unwrap();
        assert!(toml_str.contains("dimension = \"general\""));
        assert!(!toml_str.contains("[node.transform_3d]"));
        assert!(!toml_str.contains("[node.transform_2d]"));

        let mut reload = World::new();
        crate::plugin::register_node_runtime_components(&mut reload);
        crate::load::load_node(&mut reload, &registry, &toml_str).unwrap();
        let reloaded = reload.lookup_by_id(entity_id).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&reload, reloaded),
            Some(NodeDimension::General)
        );
        assert!(reload.get_component::<LocalTransform3D>(reloaded).is_none());
        assert!(reload.get_component::<LocalTransform2D>(reloaded).is_none());
    }

    /// A 3D node saves with `dimension = "3d"` and only a `[node.transform_3d]`
    /// table (even at identity); a 2D node saves with `dimension = "2d"` and only
    /// `[node.transform_2d]`. Each round-trips back to its marker and exactly its
    /// matching transform component. (2D and 3D cannot share a file under the
    /// strict edge rule, so they save to separate files.)
    #[test]
    fn save_dimensional_nodes_round_trip() {
        let registry = NodeComponentRegistry::new();

        // --- 3D node at identity ---
        let mut world_3d = World::new();
        let e3 = crate::plugin::create_node(&mut world_3d, NodeDimension::D3);
        let id3 = world_3d.assign_id(e3);
        let tree3 = save_node(&world_3d, &registry, Uuid::new_v4(), "ThreeFile", &[e3]).unwrap();
        assert_eq!(tree3.nodes[0].dimension.as_deref(), Some("3d"));
        assert!(tree3.nodes[0].transform_3d.is_some());
        assert!(tree3.nodes[0].transform_2d.is_none());
        let toml3 = to_toml_string(&tree3).unwrap();
        assert!(toml3.contains("dimension = \"3d\""));
        assert!(toml3.contains("[node.transform_3d]"));
        assert!(!toml3.contains("[node.transform_2d]"));

        let mut reload_3d = World::new();
        crate::plugin::register_node_runtime_components(&mut reload_3d);
        crate::load::load_node(&mut reload_3d, &registry, &toml3).unwrap();
        let r3 = reload_3d.lookup_by_id(id3).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&reload_3d, r3),
            Some(NodeDimension::D3)
        );
        assert!(reload_3d.get_component::<LocalTransform3D>(r3).is_some());
        assert!(reload_3d.get_component::<LocalTransform2D>(r3).is_none());

        // --- 2D node ---
        let mut world_2d = World::new();
        let e2 = crate::plugin::create_node(&mut world_2d, NodeDimension::D2);
        let id2 = world_2d.assign_id(e2);
        let tree2 = save_node(&world_2d, &registry, Uuid::new_v4(), "TwoFile", &[e2]).unwrap();
        assert_eq!(tree2.nodes[0].dimension.as_deref(), Some("2d"));
        assert!(tree2.nodes[0].transform_2d.is_some());
        assert!(tree2.nodes[0].transform_3d.is_none());
        let toml2 = to_toml_string(&tree2).unwrap();
        assert!(toml2.contains("dimension = \"2d\""));
        assert!(toml2.contains("[node.transform_2d]"));
        assert!(!toml2.contains("[node.transform_3d]"));

        let mut reload_2d = World::new();
        crate::plugin::register_node_runtime_components(&mut reload_2d);
        crate::load::load_node(&mut reload_2d, &registry, &toml2).unwrap();
        let r2 = reload_2d.lookup_by_id(id2).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&reload_2d, r2),
            Some(NodeDimension::D2)
        );
        assert!(reload_2d.get_component::<LocalTransform2D>(r2).is_some());
        assert!(reload_2d.get_component::<LocalTransform3D>(r2).is_none());
    }

    /// A strict file with an explicit `dimension` key loads and re-saves with
    /// the dimension preserved.
    #[test]
    fn strict_file_resaves_with_dimension() {
        let registry = NodeComponentRegistry::new();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "StrictFile"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "StrictRoot"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = World::new();
        crate::plugin::register_node_runtime_components(&mut world);
        crate::load::load_node(&mut world, &registry, toml).unwrap();
        let node_id = Uuid::parse_str("00000000-0000-0000-0000-0000000000bb").unwrap();
        let entity = world.lookup_by_id(node_id).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&world, entity),
            Some(NodeDimension::D3)
        );

        let resaved =
            save_node(&world, &registry, Uuid::new_v4(), "StrictFile", &[entity]).unwrap();
        assert_eq!(resaved.header.format_version, 1);
        assert_eq!(resaved.nodes[0].dimension.as_deref(), Some("3d"));
        let resaved_toml = to_toml_string(&resaved).unwrap();
        assert!(resaved_toml.contains("format_version = 1"));
        assert!(resaved_toml.contains("dimension = \"3d\""));
    }
}
