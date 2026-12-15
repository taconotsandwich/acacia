use acacia_core::__private::collections::HashMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use acacia_ecs::Resource;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScriptReferenceRegistryError {
    DuplicateScript { script: String },
    ClaimedFormerName { current: String, former: String },
    UnownedScript { script: String },
}

impl fmt::Display for ScriptReferenceRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateScript { script } => {
                write!(f, "script reference metadata already owns script '{script}'")
            }
            Self::ClaimedFormerName { current, former } => write!(
                f,
                "script reference metadata gives '{current}' the former name '{former}', \
                 which another script already has or claims"
            ),
            Self::UnownedScript { script } => {
                write!(f, "no selected script host owns authored script '{script}'")
            }
        }
    }
}

impl core::error::Error for ScriptReferenceRegistryError {}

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
/// language that supplied an entry. A host whose node files are merged without
/// its own schema also records its renamed fields' former keys and its renamed
/// scripts' former names here.
#[derive(Clone, Debug, Default)]
pub struct ScriptReferenceFieldRegistry {
    scripts: HashMap<String, Vec<ScriptReferenceField>>,
    former_keys: HashMap<String, Vec<(String, Vec<String>)>>,
    former_script_names: HashMap<String, String>,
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
    ) -> Result<(), ScriptReferenceRegistryError> {
        let script_name = script_name.into();
        if self.scripts.contains_key(&script_name) {
            return Err(ScriptReferenceRegistryError::DuplicateScript { script: script_name });
        }
        self.scripts.insert(script_name, fields);
        Ok(())
    }

    /// Record `script_name`'s renamed fields: each field's key and the keys it
    /// was authored under before, in the order its loader tries them.
    pub fn register_former_keys(&mut self, script_name: impl Into<String>, renamed: Vec<(String, Vec<String>)>) {
        if !renamed.is_empty() {
            self.former_keys.insert(script_name.into(), renamed);
        }
    }

    /// Move each value `table` stores under one of `script_name`'s former keys
    /// to the renamed field's key, the way the field reads it: its own key
    /// wins, else the first former key stored. Every former key is removed.
    pub fn rename_former_keys(&self, script_name: &str, table: &mut acacia_binary::Table) {
        for (name, former_keys) in self.former_keys.get(script_name).into_iter().flatten() {
            for former in former_keys {
                if let Some(value) = table.remove(former) {
                    table.entry(name.clone()).or_insert(value);
                }
            }
        }
    }

    /// Record that scenes may store the script `script_name` under each of
    /// `former_names`.
    pub fn register_former_script_names(&mut self, script_name: &str, former_names: impl IntoIterator<Item = String>) {
        for former in former_names {
            self.former_script_names.insert(former, String::from(script_name));
        }
    }

    /// The current name of the script stored under `name`, when `name` is one
    /// of the script's former names.
    pub fn current_script_name(&self, name: &str) -> Option<&str> {
        self.former_script_names.get(name).map(String::as_str)
    }

    pub fn remove_script(&mut self, script_name: &str) -> bool {
        self.former_keys.remove(script_name);
        self.former_script_names.retain(|_, current| current != script_name);
        self.scripts.remove(script_name).is_some()
    }

    pub fn merge(&mut self, other: &Self) -> Result<(), ScriptReferenceRegistryError> {
        let mut merged = self.clone();
        let mut scripts = other.scripts.iter().collect::<Vec<_>>();
        scripts.sort_unstable_by_key(|(left, _)| *left);
        for (script_name, fields) in scripts {
            merged.register_script(script_name, fields.clone())?;
        }
        merged.former_keys.extend(
            other
                .former_keys
                .iter()
                .map(|(script_name, renamed)| (script_name.clone(), renamed.clone())),
        );
        for (former, current) in &other.former_script_names {
            let listed = merged.former_script_names.insert(former.clone(), current.clone());
            if listed.is_some_and(|listed| listed != *current) {
                return Err(ScriptReferenceRegistryError::ClaimedFormerName {
                    current: current.clone(),
                    former: former.clone(),
                });
            }
        }
        if let Some((former, current)) = merged
            .former_script_names
            .iter()
            .find(|(former, _)| merged.scripts.contains_key(*former))
        {
            return Err(ScriptReferenceRegistryError::ClaimedFormerName {
                current: current.clone(),
                former: former.clone(),
            });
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
    ) -> Result<(), ScriptReferenceRegistryError> {
        let fields = self
            .scripts
            .get(script_name)
            .ok_or_else(|| ScriptReferenceRegistryError::UnownedScript {
                script: String::from(script_name),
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
                    for entry_value in entries.values_mut() {
                        remap_role(entry_value, role, remap);
                    }
                }
            }
            acacia_binary::Value::Array(rows) => {
                for row in rows {
                    if let Some(row) = row.as_table_mut() {
                        if let (Some(role), Some(value)) = (key, row.get_mut(DICTIONARY_KEY_FIELD)) {
                            remap_role(value, role, remap);
                        }
                        if let (Some(role), Some(value)) = (role, row.get_mut(DICTIONARY_VALUE_FIELD)) {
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

fn dotted_value_mut<'a>(table: &'a mut acacia_binary::Table, path: &str) -> Option<&'a mut acacia_binary::Value> {
    if table.contains_key(path) {
        return table.get_mut(path);
    }
    let (head, tail) = path.split_once('.')?;
    dotted_value_mut(table.get_mut(head)?.as_table_mut()?, tail)
}

fn dotted_value_mut_value<'a>(value: &'a mut acacia_binary::Value, path: &str) -> Option<&'a mut acacia_binary::Value> {
    dotted_value_mut(value.as_table_mut()?, path)
}

#[cfg(test)]
#[path = "tests/script_reference_fields/mod.rs"]
mod tests;
