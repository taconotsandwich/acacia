use std::collections::{BTreeMap, BTreeSet};

use acacia_api_desc::{DescriptorId, DescriptorKey, FieldDescriptor, FieldType, ReferenceContract};
use acacia_scripting_core::field_map::{
    blob_to_value_table, dynamic_binary_to_value, DynamicFieldKind, DynamicReferenceRole,
    FieldBlobEntry, FieldMapResource, ReferenceFieldRole, SerializedTypeOwnerKind,
    FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::{
    encode_owner_payload_from_value, ReferenceId, ReferenceMark, ReferenceRoleContract,
    ReferenceRoot, ScriptReferenceTable,
};

use crate::file::{
    decode_component_fields, encode_component_payload, try_decode_component_payload, NodeData,
};
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

pub(crate) fn repair_and_sweep_node_references(
    node: &mut NodeData,
    field_map: &FieldMapResource,
    registry: &NodeComponentRegistry,
    mut table: ScriptReferenceTable,
    dropped: &BTreeSet<ReferenceId>,
) -> Result<ScriptReferenceTable, String> {
    if !dropped.is_empty() {
        repair_script_owners(node, field_map, &table, dropped)?;
        repair_component_owners(node, field_map, registry, &table, dropped)?;
    }
    let mark = mark_reachable_node_references(
        &node.components,
        &node.scripts,
        field_map,
        registry,
        &table,
    )?;
    table.sweep(mark).map_err(|error| error.to_string())?;
    Ok(table)
}

pub(crate) fn mark_reachable_node_references(
    components: &acacia_binary::Table,
    scripts: &acacia_binary::Table,
    field_map: &FieldMapResource,
    registry: &NodeComponentRegistry,
    table: &ScriptReferenceTable,
) -> Result<ReferenceMark, String> {
    let mut roots = Vec::new();
    collect_script_roots(scripts, field_map, table, &mut roots)?;
    collect_component_roots(components, field_map, registry, table, &mut roots)?;
    table.mark(&roots).map_err(|error| error.to_string())
}

fn collect_script_roots(
    scripts: &acacia_binary::Table,
    field_map: &FieldMapResource,
    table: &ScriptReferenceTable,
    roots: &mut Vec<ReferenceRoot>,
) -> Result<(), String> {
    for (script_name, value) in scripts {
        let layout = field_map.get_by_name(script_name).ok_or_else(|| {
            format!(
                "script owner {script_name:?} has no authoritative field-map layout; reference reachability is unknown"
            )
        })?;
        if !layout_contains_references(layout) {
            continue;
        }
        let owner = value
            .as_table()
            .ok_or_else(|| format!("script owner {script_name:?} payload is not a table"))?;
        let payload = encode_owner_payload_from_value(layout, owner)
            .map_err(|message| format!("script owner {script_name:?}: {message}"))?;
        roots.extend(
            table
                .roots_from_owner_payload(SerializedTypeOwnerKind::Script, layout.type_id, &payload)
                .map_err(|error| format!("script owner {script_name:?}: {error}"))?,
        );
    }
    Ok(())
}

fn collect_component_roots(
    components: &acacia_binary::Table,
    field_map: &FieldMapResource,
    registry: &NodeComponentRegistry,
    table: &ScriptReferenceTable,
    roots: &mut Vec<ReferenceRoot>,
) -> Result<(), String> {
    for (component_key, value) in components {
        let descriptor = resolve_component_descriptor(registry, component_key).ok_or_else(|| {
            format!(
                "component owner {component_key:?} has no authoritative descriptor; reference reachability is unknown"
            )
        })?;
        if !descriptor
            .component_descriptor
            .fields
            .iter()
            .any(|field| field.ty.contains_reference())
        {
            continue;
        }
        let owner = decode_component_owner(component_key, value, descriptor)?;
        let layout = component_owner_layout(descriptor, field_map)?;
        validate_component_layout(descriptor, layout, table)?;
        let payload = encode_owner_payload_from_value(layout, &owner)
            .map_err(|message| format!("component owner {:?}: {message}", descriptor.name))?;
        roots.extend(
            table
                .roots_from_owner_payload(SerializedTypeOwnerKind::Script, layout.type_id, &payload)
                .map_err(|error| format!("component owner {:?}: {error}", descriptor.name))?,
        );
    }
    Ok(())
}

fn repair_script_owners(
    node: &mut NodeData,
    field_map: &FieldMapResource,
    table: &ScriptReferenceTable,
    dropped: &BTreeSet<ReferenceId>,
) -> Result<(), String> {
    for (script_name, value) in &mut node.scripts {
        let layout = field_map.get_by_name(script_name).ok_or_else(|| {
            format!(
                "script owner {script_name:?} has no authoritative field-map layout; reference reachability is unknown"
            )
        })?;
        if !layout_contains_references(layout) {
            continue;
        }
        let owner = value
            .as_table_mut()
            .ok_or_else(|| format!("script owner {script_name:?} payload is not a table"))?;
        repair_owner_table(
            owner,
            layout,
            table,
            dropped,
            &format!("script owner {script_name:?}"),
        )?;
    }
    Ok(())
}

fn repair_component_owners(
    node: &mut NodeData,
    field_map: &FieldMapResource,
    registry: &NodeComponentRegistry,
    table: &ScriptReferenceTable,
    dropped: &BTreeSet<ReferenceId>,
) -> Result<(), String> {
    let keys = node.components.keys().cloned().collect::<Vec<_>>();
    for component_key in keys {
        let descriptor = resolve_component_descriptor(registry, &component_key).ok_or_else(|| {
            format!(
                "component owner {component_key:?} has no authoritative descriptor; reference reachability is unknown"
            )
        })?;
        if !descriptor
            .component_descriptor
            .fields
            .iter()
            .any(|field| field.ty.contains_reference())
        {
            continue;
        }
        let stored = node
            .components
            .get(&component_key)
            .cloned()
            .ok_or_else(|| format!("component owner {component_key:?} disappeared"))?;
        let mut owner = decode_component_owner(&component_key, &stored, descriptor)?;
        let layout = component_owner_layout(descriptor, field_map)?;
        repair_owner_table(
            &mut owner,
            layout,
            table,
            dropped,
            &format!("component owner {:?}", descriptor.name),
        )?;
        let repaired = if component_key.parse::<DescriptorId>().is_ok() {
            encode_component_payload(
                &descriptor.component_descriptor,
                acacia_binary::Value::Table(owner),
            )
            .map_err(|message| format!("component owner {:?}: {message}", descriptor.name))?
        } else {
            acacia_binary::Value::Table(owner)
        };
        node.components.insert(component_key, repaired);
    }
    Ok(())
}

fn repair_owner_table(
    owner: &mut acacia_binary::Table,
    layout: &FieldBlobEntry,
    table: &ScriptReferenceTable,
    dropped: &BTreeSet<ReferenceId>,
    label: &str,
) -> Result<(), String> {
    let payload = encode_owner_payload_from_value(layout, owner)
        .map_err(|message| format!("{label}: {message}"))?;
    let remapped = table
        .schema()
        .remap_owner_payload_references(
            SerializedTypeOwnerKind::Script,
            layout.type_id,
            &payload,
            |target| {
                Ok(if dropped.contains(&target) {
                    ReferenceId::NULL
                } else {
                    target
                })
            },
        )
        .map_err(|error| format!("{label}: {error}"))?;
    table
        .roots_from_owner_payload(SerializedTypeOwnerKind::Script, layout.type_id, &remapped)
        .map_err(|error| format!("{label}: {error}"))?;

    if remapped.fixed() != payload.fixed() {
        let decoded = blob_to_value_table(remapped.fixed(), &layout.fields);
        for field in &layout.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID
                || owner_table_value(owner, &field.name).is_none()
            {
                continue;
            }
            let replacement = owner_table_value(&decoded, &field.name)
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "{label}: fixed RID field {:?} could not be decoded",
                        field.name
                    )
                })?;
            *owner_table_value_mut(owner, &field.name).ok_or_else(|| {
                format!("{label}: fixed RID field {:?} disappeared", field.name)
            })? = replacement;
        }
    }

    for field in &layout.dynamic_fields {
        if !field.contains_reference_rid() || owner_table_value(owner, &field.name).is_none() {
            continue;
        }
        let Some(original) = payload.dynamic().get(&field.name) else {
            continue;
        };
        let remapped_bytes = remapped
            .dynamic()
            .get(&field.name)
            .ok_or_else(|| format!("{label}: dynamic field {:?} disappeared", field.name))?;
        if remapped_bytes == original {
            continue;
        }
        let replacement = dynamic_binary_to_value(remapped_bytes, field).ok_or_else(|| {
            format!(
                "{label}: dynamic field {:?} could not be decoded",
                field.name
            )
        })?;
        *owner_table_value_mut(owner, &field.name)
            .ok_or_else(|| format!("{label}: dynamic field {:?} disappeared", field.name))? =
            replacement;
    }
    Ok(())
}

fn resolve_component_descriptor<'a>(
    registry: &'a NodeComponentRegistry,
    component_key: &str,
) -> Option<&'a NodeComponentDescriptor> {
    registry
        .get_by_name(component_key)
        .or_else(|| {
            component_key
                .parse::<DescriptorId>()
                .ok()
                .and_then(|id| registry.get_by_descriptor_id(id))
        })
        .or_else(|| {
            DescriptorKey::new(component_key.to_owned())
                .ok()
                .and_then(|key| registry.get_by_descriptor_key(&key))
        })
}

fn decode_component_owner(
    component_key: &str,
    value: &acacia_binary::Value,
    descriptor: &NodeComponentDescriptor,
) -> Result<acacia_binary::Table, String> {
    if component_key.parse::<DescriptorId>().is_ok() {
        let payload = try_decode_component_payload(component_key, value)
            .map_err(|message| format!("component owner {:?}: {message}", descriptor.name))?;
        return decode_component_fields(&descriptor.component_descriptor, &payload.fields)
            .map_err(|message| format!("component owner {:?}: {message}", descriptor.name));
    }
    value.as_table().cloned().ok_or_else(|| {
        format!(
            "component owner {:?} payload is not a table",
            descriptor.name
        )
    })
}

fn component_owner_layout<'a>(
    descriptor: &NodeComponentDescriptor,
    field_map: &'a FieldMapResource,
) -> Result<&'a FieldBlobEntry, String> {
    let full_name = descriptor
        .component_descriptor
        .key
        .as_str()
        .strip_prefix("script://GameAssembly/")
        .ok_or_else(|| {
            format!(
                "component owner {:?} has reference fields but is not a script://GameAssembly serialized owner",
                descriptor.name
            )
        })?;
    let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
    field_map.get_by_id(type_id).ok_or_else(|| {
        format!(
            "component owner {:?} has no authoritative field-map layout; reference reachability is unknown",
            descriptor.name
        )
    })
}

fn layout_contains_references(layout: &FieldBlobEntry) -> bool {
    layout
        .fields
        .iter()
        .any(|field| field.type_tag == FIELD_TAG_REFERENCE_RID)
        || layout
            .dynamic_fields
            .iter()
            .any(|field| field.contains_reference_rid())
}

fn validate_component_layout(
    descriptor: &NodeComponentDescriptor,
    layout: &FieldBlobEntry,
    table: &ScriptReferenceTable,
) -> Result<(), String> {
    let mut api_contracts = BTreeMap::new();
    collect_descriptor_reference_contracts(
        &descriptor.component_descriptor.fields,
        "",
        &mut api_contracts,
    )?;
    let roles = table
        .schema()
        .owner_reference_role_contracts(SerializedTypeOwnerKind::Script, layout.type_id)
        .map_err(|error| error.to_string())?;
    for role in roles {
        let path = declaration_role_path(layout, role.field_name(), role.role())?;
        let contract = api_contracts.remove(&path).ok_or_else(|| {
            format!(
                "component owner {:?} field-map role {path:?} has no matching API reference leaf",
                descriptor.name
            )
        })?;
        validate_contract(contract, role.contract(), table)?;
    }
    if let Some(path) = api_contracts.keys().next() {
        return Err(format!(
            "component owner {:?} API reference leaf {path:?} has no matching field-map role",
            descriptor.name
        ));
    }
    Ok(())
}

fn declaration_role_path(
    layout: &FieldBlobEntry,
    field_name: &str,
    role: &ReferenceFieldRole,
) -> Result<String, String> {
    match role {
        ReferenceFieldRole::Fixed => Ok(field_name.to_string()),
        ReferenceFieldRole::Dynamic {
            role,
            aggregate_path,
        } => {
            let field = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == field_name)
                .ok_or_else(|| {
                    format!("field-map reference role names absent dynamic field {field_name:?}")
                })?;
            let mut path = field_name.to_string();
            match (field.kind, role) {
                (DynamicFieldKind::Scalar, DynamicReferenceRole::Value) => {}
                (
                    DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
                    DynamicReferenceRole::Element,
                ) => path.push_str("[]"),
                (DynamicFieldKind::Dictionary, DynamicReferenceRole::Value) => {
                    path.push_str("[].Value")
                }
                _ => {
                    return Err(format!(
                        "field-map reference role for dynamic field {field_name:?} disagrees with its collection kind"
                    ));
                }
            }
            if let Some(aggregate_path) = aggregate_path {
                path.push('.');
                path.push_str(aggregate_path);
            }
            Ok(path)
        }
    }
}

fn collect_descriptor_reference_contracts<'a>(
    fields: &'a [FieldDescriptor],
    prefix: &str,
    contracts: &mut BTreeMap<String, &'a ReferenceContract>,
) -> Result<(), String> {
    for field in fields {
        let path = if prefix.is_empty() {
            field.name.clone()
        } else {
            format!("{prefix}.{}", field.name)
        };
        collect_descriptor_type_contracts(&field.ty, &path, contracts)?;
    }
    Ok(())
}

fn collect_descriptor_type_contracts<'a>(
    ty: &'a FieldType,
    path: &str,
    contracts: &mut BTreeMap<String, &'a ReferenceContract>,
) -> Result<(), String> {
    match ty {
        FieldType::Reference { contract } => {
            if contracts.insert(path.to_string(), contract).is_some() {
                return Err(format!("API descriptor repeats reference leaf {path:?}"));
            }
        }
        FieldType::Table { fields } => {
            collect_descriptor_reference_contracts(fields, path, contracts)?
        }
        FieldType::Array { element } => {
            collect_descriptor_type_contracts(element, &format!("{path}[]"), contracts)?
        }
        _ => {}
    }
    Ok(())
}

fn validate_contract(
    descriptor: &ReferenceContract,
    metadata: &ReferenceRoleContract,
    table: &ScriptReferenceTable,
) -> Result<(), String> {
    if descriptor.declared_type != metadata.declared_type() {
        return Err(format!(
            "API reference contract {:?} disagrees with field-map contract {:?}",
            descriptor.declared_type,
            metadata.declared_type()
        ));
    }
    let mut descriptor_implementers = descriptor
        .implementers
        .iter()
        .map(|entry| (entry.type_id, entry.full_name.as_str()))
        .collect::<Vec<_>>();
    descriptor_implementers.sort_unstable();
    let mut metadata_implementers = metadata
        .implementations()
        .map(|entry| {
            (
                entry.concrete_type_id(),
                table
                    .canonical_reference_type_name(entry.concrete_type_id())
                    .unwrap_or("<unknown reference type>"),
            )
        })
        .collect::<Vec<_>>();
    metadata_implementers.sort_unstable();
    if descriptor_implementers != metadata_implementers {
        return Err(format!(
            "API reference contract {:?} implementers disagree with the field map",
            descriptor.declared_type
        ));
    }
    Ok(())
}

fn owner_table_value<'a>(
    table: &'a acacia_binary::Table,
    path: &str,
) -> Option<&'a acacia_binary::Value> {
    if let Some(value) = table.get(path) {
        return Some(value);
    }
    let (head, tail) = path.split_once('.')?;
    owner_table_value(table.get(head)?.as_table()?, tail)
}

fn owner_table_value_mut<'a>(
    table: &'a mut acacia_binary::Table,
    path: &str,
) -> Option<&'a mut acacia_binary::Value> {
    if table.contains_key(path) {
        return table.get_mut(path);
    }
    let (head, tail) = path.split_once('.')?;
    owner_table_value_mut(table.get_mut(head)?.as_table_mut()?, tail)
}
