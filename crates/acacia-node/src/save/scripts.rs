#[cfg(feature = "scripting")]
use super::writer::*;

#[cfg(feature = "scripting")]
pub(super) fn collect_script_tables(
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
        for (authored_name, blob) in pending_entries {
            let pending_enabled = pending.is_enabled(authored_name).unwrap_or(true);
            let script_name = authored_name;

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
                        NodeError::ScriptFieldNormalization {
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
