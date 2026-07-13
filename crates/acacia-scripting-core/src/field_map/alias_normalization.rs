//! Alias-aware normalization of one authored script-field layer.

use super::dynamic_field::{is_null_toml_value, DICTIONARY_KEY_FIELD, DICTIONARY_VALUE_FIELD};
use super::types::{
    AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, DYNAMIC_TAG_AGGREGATE,
};

/// Rewrite every recognized canonical or historical path in one authored layer
/// to the current canonical flat path. Unknown data is retained verbatim.
/// Multiple physical occurrences of one logical field are rejected even when
/// their values are equal.
pub fn canonicalize_authored_script_table(
    table: &toml::Table,
    entry: &FieldBlobEntry,
) -> Result<toml::Table, String> {
    let mut normalized = table.clone();
    for field in &entry.fields {
        normalize_path(&mut normalized, &field.name, &field.aliases, "script field")?;
    }
    for field in &entry.dynamic_fields {
        let Some(mut value) =
            take_logical_value(&mut normalized, &field.name, &field.aliases, "script field")?
        else {
            continue;
        };
        normalize_dynamic_aggregates(&mut value, field)?;
        normalized.insert(field.name.clone(), value);
    }
    Ok(normalized)
}

fn normalize_path(
    table: &mut toml::Table,
    canonical: &str,
    aliases: &[String],
    label: &str,
) -> Result<(), String> {
    let Some(value) = take_logical_value(table, canonical, aliases, label)? else {
        return Ok(());
    };
    table.insert(canonical.to_owned(), value);
    Ok(())
}

fn take_logical_value(
    table: &mut toml::Table,
    canonical: &str,
    aliases: &[String],
    label: &str,
) -> Result<Option<toml::Value>, String> {
    let mut occurrences = Vec::new();
    for accepted in std::iter::once(canonical).chain(aliases.iter().map(String::as_str)) {
        if table.contains_key(accepted) {
            occurrences.push(Occurrence::Literal(accepted));
        }
        if accepted.contains('.') && nested_value(table, accepted).is_some() {
            occurrences.push(Occurrence::Nested(accepted));
        }
    }

    match occurrences.as_slice() {
        [] => Ok(None),
        [Occurrence::Literal(path)] => Ok(table.remove(*path)),
        [Occurrence::Nested(path)] => Ok(remove_nested_value(table, path)),
        _ => Err(format!(
            "{label} {canonical:?} appears more than once through its canonical or alias paths"
        )),
    }
}

#[derive(Clone, Copy)]
enum Occurrence<'a> {
    Literal(&'a str),
    Nested(&'a str),
}

fn nested_value<'a>(table: &'a toml::Table, path: &str) -> Option<&'a toml::Value> {
    let mut segments = path.split('.');
    let first = segments.next()?;
    let mut value = table.get(first)?;
    for segment in segments {
        value = value.as_table()?.get(segment)?;
    }
    Some(value)
}

fn remove_nested_value(table: &mut toml::Table, path: &str) -> Option<toml::Value> {
    let segments = path.split('.').collect::<Vec<_>>();
    remove_nested_segments(table, &segments)
}

fn remove_nested_segments(table: &mut toml::Table, segments: &[&str]) -> Option<toml::Value> {
    let (head, tail) = segments.split_first()?;
    if tail.is_empty() {
        return table.remove(*head);
    }
    let (value, remove_child) = {
        let child = table.get_mut(*head)?.as_table_mut()?;
        let value = remove_nested_segments(child, tail)?;
        (value, child.is_empty())
    };
    if remove_child {
        table.remove(*head);
    }
    Some(value)
}

fn normalize_dynamic_aggregates(
    value: &mut toml::Value,
    field: &DynamicFieldEntry,
) -> Result<(), String> {
    match field.kind {
        DynamicFieldKind::Scalar => {
            normalize_role(value, field.value_tag, &field.value_layout, &field.name)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            if is_null_toml_value(value) {
                return Ok(());
            }
            let Some(items) = value.as_array_mut() else {
                return Ok(());
            };
            for (index, item) in items.iter_mut().enumerate() {
                normalize_role(
                    item,
                    field.element_tag,
                    &field.element_layout,
                    &format!("{}[{index}]", field.name),
                )?;
            }
            Ok(())
        }
        DynamicFieldKind::Dictionary => normalize_dictionary_aggregates(value, field),
    }
}

fn normalize_dictionary_aggregates(
    value: &mut toml::Value,
    field: &DynamicFieldEntry,
) -> Result<(), String> {
    if is_null_toml_value(value) {
        return Ok(());
    }
    match value {
        toml::Value::Array(rows) => {
            for (index, row) in rows.iter_mut().enumerate() {
                if let Some(row) = row.as_table_mut() {
                    if let Some(key) = row.get_mut(DICTIONARY_KEY_FIELD) {
                        normalize_role(
                            key,
                            field.key_tag,
                            &field.key_layout,
                            &format!("{}[{index}].Key", field.name),
                        )?;
                    }
                    if let Some(value) = row.get_mut(DICTIONARY_VALUE_FIELD) {
                        normalize_role(
                            value,
                            field.value_tag,
                            &field.value_layout,
                            &format!("{}[{index}].Value", field.name),
                        )?;
                    }
                    continue;
                }
                let Some(pair) = row.as_array_mut().filter(|pair| pair.len() == 2) else {
                    continue;
                };
                let (key, value) = pair.split_at_mut(1);
                normalize_role(
                    &mut key[0],
                    field.key_tag,
                    &field.key_layout,
                    &format!("{}[{index}].Key", field.name),
                )?;
                normalize_role(
                    &mut value[0],
                    field.value_tag,
                    &field.value_layout,
                    &format!("{}[{index}].Value", field.name),
                )?;
            }
        }
        toml::Value::Table(entries) => {
            for (key, value) in entries {
                normalize_role(
                    value,
                    field.value_tag,
                    &field.value_layout,
                    &format!("{}.Value[{key:?}]", field.name),
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn normalize_role(
    value: &mut toml::Value,
    tag: u8,
    layout: &[AggregateLeaf],
    context: &str,
) -> Result<(), String> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return Ok(());
    }
    let Some(table) = value.as_table() else {
        return Ok(());
    };
    let mut normalized = table.clone();
    for leaf in layout {
        normalize_path(
            &mut normalized,
            &leaf.path,
            &leaf.aliases,
            &format!("aggregate leaf in {context}"),
        )?;
    }
    *value = toml::Value::Table(normalized);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_map::dynamic_field::dictionary_row;
    use crate::field_map::{DynamicFieldDefault, FieldEntry, DYNAMIC_TAG_I32, FIELD_TAG_NODE_REF};

    fn entry() -> FieldBlobEntry {
        crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 1,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 8,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Stats.Count".into(),
                aliases: vec!["Old.Count".into()],
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "Targets".into(),
                aliases: vec!["OldTargets".into()],
                element_layout: vec![AggregateLeaf {
                    path: "Node.Id".into(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec!["OldNode.Id".into()],
                }],
                key_layout: vec![],
                value_layout: vec![],
            }],
            default_blob: vec![0; 8],
            dynamic_defaults: Vec::<DynamicFieldDefault>::new(),
        })
        .expect("seal canonical v8 field-map fixture")
    }

    #[test]
    fn canonicalizes_nested_and_literal_aliases_and_preserves_unknowns() {
        let table = toml::toml! {
            Unknown = 7
            [Old]
            Count = 3
            [[OldTargets]]
            [OldTargets.OldNode]
            Id = "00000000-0000-0000-0000-000000000001"
        };
        let normalized = canonicalize_authored_script_table(&table, &entry()).unwrap();
        assert_eq!(normalized["Stats.Count"].as_integer(), Some(3));
        assert_eq!(normalized["Unknown"].as_integer(), Some(7));
        assert!(!normalized.contains_key("Old"));
        let target = normalized["Targets"].as_array().unwrap()[0]
            .as_table()
            .unwrap();
        assert!(target.contains_key("Node.Id"));
        assert!(!target.contains_key("OldNode"));
    }

    #[test]
    fn rejects_equal_duplicate_occurrences_within_one_layer() {
        let mut table = toml::Table::new();
        table.insert("Stats.Count".into(), toml::Value::Integer(3));
        table.insert("Old".into(), toml::Value::Table(toml::toml! { Count = 3 }));
        assert!(canonicalize_authored_script_table(&table, &entry())
            .unwrap_err()
            .contains("more than once"));
    }

    #[test]
    fn canonicalizes_aggregate_dictionary_key_value_and_set_roles() {
        let layout = || {
            vec![AggregateLeaf {
                path: "New.Id".into(),
                tag: DYNAMIC_TAG_I32,
                aliases: vec!["Old.Id".into()],
            }]
        };
        let mut entry = entry();
        entry.fields.clear();
        entry.dynamic_fields = vec![
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_AGGREGATE,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                name: "Map".into(),
                aliases: vec![],
                element_layout: vec![],
                key_layout: layout(),
                value_layout: layout(),
            },
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Set,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "Set".into(),
                aliases: vec![],
                element_layout: layout(),
                key_layout: vec![],
                value_layout: vec![],
            },
        ];
        let aggregate = |value| {
            toml::Value::Table(toml::Table::from_iter([(
                "Old.Id".into(),
                toml::Value::Integer(value),
            )]))
        };
        let row = dictionary_row(aggregate(1), aggregate(2));
        let table = toml::Table::from_iter([
            ("Map".into(), toml::Value::Array(vec![row])),
            ("Set".into(), toml::Value::Array(vec![aggregate(3)])),
        ]);

        let normalized = canonicalize_authored_script_table(&table, &entry).unwrap();
        let row = normalized["Map"].as_array().unwrap()[0].as_table().unwrap();
        assert_eq!(row["Key"]["New.Id"].as_integer(), Some(1));
        assert_eq!(row["Value"]["New.Id"].as_integer(), Some(2));
        assert_eq!(
            normalized["Set"].as_array().unwrap()[0]["New.Id"].as_integer(),
            Some(3)
        );
    }
}
