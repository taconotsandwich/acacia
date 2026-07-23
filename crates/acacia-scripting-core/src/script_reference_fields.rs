use std::collections::HashMap;

use acacia_ecs::Resource;

const DICTIONARY_KEY_FIELD: &str = "Key";
const DICTIONARY_VALUE_FIELD: &str = "Value";

/// The node-reference positions within one authored value.
///
/// `Direct` means the value itself is a UUID string. `Nested` names the
/// aggregate members whose values are UUID strings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScriptReferenceValueShape {
    Direct,
    Nested(Vec<String>),
}

/// The authored container shape for one script field that contains node
/// references.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScriptReferenceFieldShape {
    Value(ScriptReferenceValueShape),
    Sequence(ScriptReferenceValueShape),
    Dictionary {
        key: Option<ScriptReferenceValueShape>,
        value: Option<ScriptReferenceValueShape>,
    },
}

/// Language-neutral node-reference metadata for one authored script field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptReferenceField {
    pub name: String,
    pub shape: ScriptReferenceFieldShape,
}

impl ScriptReferenceField {
    pub fn direct(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            shape: ScriptReferenceFieldShape::Value(ScriptReferenceValueShape::Direct),
        }
    }
}

/// Canonical authored-reference metadata for every selected script host.
///
/// Native manifests and managed field metadata register into this one table.
/// Node loading uses the table's single remapper and never branches on the
/// language that supplied an entry.
#[derive(Clone, Debug, Default)]
pub struct ScriptReferenceFieldRegistry {
    scripts: HashMap<String, Vec<ScriptReferenceField>>,
}

impl Resource for ScriptReferenceFieldRegistry {}

impl ScriptReferenceFieldRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains_script(&self, script_name: &str) -> bool {
        self.scripts.contains_key(script_name)
    }

    pub fn register_script(
        &mut self,
        script_name: impl Into<String>,
        fields: Vec<ScriptReferenceField>,
    ) -> Result<(), String> {
        let script_name = script_name.into();
        if self.scripts.contains_key(&script_name) {
            return Err(format!(
                "script reference metadata already owns script '{script_name}'"
            ));
        }
        self.scripts.insert(script_name, fields);
        Ok(())
    }

    pub fn remove_script(&mut self, script_name: &str) -> bool {
        self.scripts.remove(script_name).is_some()
    }

    pub fn merge(&mut self, other: &Self) -> Result<(), String> {
        let mut merged = self.clone();
        let mut scripts = other.scripts.iter().collect::<Vec<_>>();
        scripts.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        for (script_name, fields) in scripts {
            merged.register_script(script_name, fields.clone())?;
        }
        *self = merged;
        Ok(())
    }

    pub fn script_names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.scripts.keys().map(String::as_str)
    }

    pub fn fields(&self, script_name: &str) -> Option<&[ScriptReferenceField]> {
        self.scripts.get(script_name).map(Vec::as_slice)
    }

    pub fn remap_node_references(
        &self,
        script_name: &str,
        table: &mut acacia_binary::Table,
        mut remap: impl FnMut(&str) -> Option<String>,
    ) -> Result<(), String> {
        let fields = self.scripts.get(script_name).ok_or_else(|| {
            format!("no selected script host owns authored script '{script_name}'")
        })?;
        for field in fields {
            let Some(value) = dotted_value_mut(table, &field.name) else {
                continue;
            };
            remap_reference_field_value(value, &field.shape, &mut remap);
        }
        Ok(())
    }
}

pub(crate) fn remap_reference_field_value(
    value: &mut acacia_binary::Value,
    shape: &ScriptReferenceFieldShape,
    remap: &mut impl FnMut(&str) -> Option<String>,
) {
    match shape {
        ScriptReferenceFieldShape::Value(role) => remap_role(value, role, remap),
        ScriptReferenceFieldShape::Sequence(role) => {
            if let Some(items) = value.as_array_mut() {
                for item in items {
                    remap_role(item, role, remap);
                }
            }
        }
        ScriptReferenceFieldShape::Dictionary { key, value: role } => match value {
            acacia_binary::Value::Table(entries) => {
                if let Some(role) = role {
                    for (_, entry_value) in entries.iter_mut() {
                        remap_role(entry_value, role, remap);
                    }
                }
            }
            acacia_binary::Value::Array(rows) => {
                for row in rows {
                    if let Some(row) = row.as_table_mut() {
                        if let (Some(role), Some(value)) = (key, row.get_mut(DICTIONARY_KEY_FIELD))
                        {
                            remap_role(value, role, remap);
                        }
                        if let (Some(role), Some(value)) =
                            (role, row.get_mut(DICTIONARY_VALUE_FIELD))
                        {
                            remap_role(value, role, remap);
                        }
                        continue;
                    }
                    let Some(pair) = row.as_array_mut() else {
                        continue;
                    };
                    if pair.len() != 2 {
                        continue;
                    }
                    let (stored_key, stored_value) = pair.split_at_mut(1);
                    if let Some(role) = key {
                        remap_role(&mut stored_key[0], role, remap);
                    }
                    if let Some(role) = role {
                        remap_role(&mut stored_value[0], role, remap);
                    }
                }
            }
            _ => {}
        },
    }
}

fn remap_role(
    value: &mut acacia_binary::Value,
    shape: &ScriptReferenceValueShape,
    remap: &mut impl FnMut(&str) -> Option<String>,
) {
    match shape {
        ScriptReferenceValueShape::Direct => remap_string(value, remap),
        ScriptReferenceValueShape::Nested(paths) => {
            for path in paths {
                if let Some(value) = dotted_value_mut_value(value, path) {
                    remap_string(value, remap);
                }
            }
        }
    }
}

fn remap_string(value: &mut acacia_binary::Value, remap: &mut impl FnMut(&str) -> Option<String>) {
    let acacia_binary::Value::String(stored) = value else {
        return;
    };
    if let Some(replacement) = remap(stored) {
        *stored = replacement;
    }
}

fn dotted_value_mut<'a>(
    table: &'a mut acacia_binary::Table,
    path: &str,
) -> Option<&'a mut acacia_binary::Value> {
    if table.contains_key(path) {
        return table.get_mut(path);
    }
    let (head, tail) = path.split_once('.')?;
    dotted_value_mut(table.get_mut(head)?.as_table_mut()?, tail)
}

fn dotted_value_mut_value<'a>(
    value: &'a mut acacia_binary::Value,
    path: &str,
) -> Option<&'a mut acacia_binary::Value> {
    dotted_value_mut(value.as_table_mut()?, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaps_direct_sequence_and_nested_dictionary_references() {
        let mut registry = ScriptReferenceFieldRegistry::new();
        registry
            .register_script(
                "game::Refs",
                vec![
                    ScriptReferenceField::direct("target"),
                    ScriptReferenceField {
                        name: "targets".to_owned(),
                        shape: ScriptReferenceFieldShape::Sequence(
                            ScriptReferenceValueShape::Direct,
                        ),
                    },
                    ScriptReferenceField {
                        name: "lookup".to_owned(),
                        shape: ScriptReferenceFieldShape::Dictionary {
                            key: None,
                            value: Some(ScriptReferenceValueShape::Nested(vec!["node".to_owned()])),
                        },
                    },
                ],
            )
            .unwrap();
        let mut nested = acacia_binary::Table::new();
        nested.insert(
            "node".to_owned(),
            acacia_binary::Value::String("old".to_owned()),
        );
        let mut table = acacia_binary::Table::new();
        table.insert(
            "target".to_owned(),
            acacia_binary::Value::String("old".to_owned()),
        );
        table.insert(
            "targets".to_owned(),
            acacia_binary::Value::Array(vec![acacia_binary::Value::String("old".to_owned())]),
        );
        table.insert(
            "lookup".to_owned(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                "key".to_owned(),
                acacia_binary::Value::Table(nested),
            )])),
        );

        registry
            .remap_node_references("game::Refs", &mut table, |stored| {
                (stored == "old").then(|| "new".to_owned())
            })
            .unwrap();

        assert_eq!(table["target"].as_str(), Some("new"));
        assert_eq!(
            table["targets"]
                .as_array()
                .and_then(|items| items[0].as_str()),
            Some("new")
        );
        assert_eq!(
            table["lookup"]
                .as_table()
                .and_then(|lookup| lookup["key"].as_table())
                .and_then(|entry| entry["node"].as_str()),
            Some("new")
        );
    }

    #[test]
    fn rejects_duplicate_script_owners() {
        let mut registry = ScriptReferenceFieldRegistry::new();
        registry.register_script("game::A", Vec::new()).unwrap();
        assert!(registry.register_script("game::A", Vec::new()).is_err());
    }
}
