use super::{Value, reference_value};
use acacia_ecs::World;
use acacia_node::NodeFile;
use acacia_scripting_core::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_ASSET_REF,
    FieldBlobEntry, FieldMapResource, blob_to_value_table, canonicalize_authored_script_table,
    dynamic_binary_to_value,
};

pub(super) fn collect(
    world: &World,
    scene: &NodeFile,
    registry: &acacia_node::NodeComponentRegistry,
    references: &mut Vec<String>,
) {
    let Some(metadata) = world.get_resource::<FieldMapResource>() else {
        return;
    };
    for node in &scene.nodes {
        for (name, fields) in &node.scripts {
            let (Some(entry), Some(fields)) = (metadata.get_by_name(name), fields.as_table())
            else {
                continue;
            };
            let mut defaults = blob_to_value_table(&entry.default_blob, &entry.fields);
            for field in &entry.dynamic_fields {
                if let Some(value) = entry
                    .dynamic_defaults
                    .iter()
                    .find(|default| default.name == field.name)
                    .and_then(|default| dynamic_binary_to_value(&default.bytes, field))
                {
                    defaults.insert(field.name.clone(), value);
                }
            }
            // Former keys move to the current ones; a table load rejects keeps its raw shape.
            let fields = canonicalize_authored_script_table(fields, entry)
                .unwrap_or_else(|_| fields.clone());
            collect_fields(entry, &fields, &defaults, references);
        }
        let swept = acacia_node::materialize_node_reference_table(node, &metadata, registry)
            .ok()
            .flatten()
            .and_then(|table| {
                acacia_node::file::SerializedReferenceTable::from_script_reference_table(&table)
                    .ok()
            });
        let Some(swept) = swept else {
            continue;
        };
        for (_, value) in swept.entries() {
            let Some(entry) = metadata.reference_type_by_id(value.type_id()) else {
                continue;
            };
            let entry = &entry.field_blob;
            let mut fields = blob_to_value_table(value.fixed(), &entry.fields);
            for field in &entry.dynamic_fields {
                if let Some(value) = value
                    .dynamic()
                    .get(&field.name)
                    .and_then(|bytes| dynamic_binary_to_value(bytes, field))
                {
                    fields.insert(field.name.clone(), value);
                }
            }
            collect_fields(entry, &fields, &acacia_binary::Table::new(), references);
        }
    }
}

fn get<'a>(fields: &'a acacia_binary::Table, name: &str) -> Option<&'a Value> {
    if let Some(value) = fields.get(name) {
        return Some(value);
    }
    let (head, tail) = name.split_once('.')?;
    get(fields.get(head)?.as_table()?, tail)
}

fn collect_fields(
    entry: &FieldBlobEntry,
    fields: &acacia_binary::Table,
    defaults: &acacia_binary::Table,
    references: &mut Vec<String>,
) {
    for field in entry
        .fields
        .iter()
        .filter(|field| field.type_tag == FIELD_TAG_ASSET_REF)
    {
        if let Some(value) = get(fields, &field.name).or_else(|| get(defaults, &field.name)) {
            reference_value(value, references);
        }
    }
    for field in &entry.dynamic_fields {
        if let Some(value) = get(fields, &field.name).or_else(|| get(defaults, &field.name)) {
            dynamic(field, value, references);
        }
    }
}

fn role(tag: u8, leaves: &[AggregateLeaf], value: &Value, references: &mut Vec<String>) {
    if tag == FIELD_TAG_ASSET_REF {
        reference_value(value, references);
    } else if tag == DYNAMIC_TAG_AGGREGATE {
        let Some(fields) = value.as_table() else {
            return;
        };
        for leaf in leaves.iter().filter(|leaf| leaf.tag == FIELD_TAG_ASSET_REF) {
            if let Some(value) = get(fields, &leaf.path) {
                reference_value(value, references);
            }
        }
    }
}

fn dynamic(field: &DynamicFieldEntry, value: &Value, references: &mut Vec<String>) {
    match field.kind {
        DynamicFieldKind::Scalar => role(field.value_tag, &field.value_layout, value, references),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            if let Some(values) = value.as_array() {
                for value in values {
                    role(field.element_tag, &field.element_layout, value, references);
                }
            }
        }
        DynamicFieldKind::Dictionary => match value {
            Value::Table(entries) => {
                for (key, value) in entries {
                    role(
                        field.key_tag,
                        &field.key_layout,
                        &Value::String(key.clone()),
                        references,
                    );
                    role(field.value_tag, &field.value_layout, value, references);
                }
            }
            Value::Array(rows) => {
                for row in rows {
                    let pair = if let Some(row) = row.as_table() {
                        row.get("Key").zip(row.get("Value"))
                    } else {
                        row.as_array()
                            .filter(|row| row.len() == 2)
                            .map(|row| (&row[0], &row[1]))
                    };
                    if let Some((key, value)) = pair {
                        role(field.key_tag, &field.key_layout, key, references);
                        role(field.value_tag, &field.value_layout, value, references);
                    }
                }
            }
            _ => {}
        },
    }
}
