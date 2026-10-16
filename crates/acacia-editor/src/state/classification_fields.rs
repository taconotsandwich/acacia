use super::value_format::read_settings_table;
use acacia_binary::Value;
use acacia_ecs::TagRegistry;
use std::path::Path;

pub(super) fn registered_tags(project: &Path) -> Vec<String> {
    let table = read_settings_table(project, acacia_app::SettingsScope::Project, "tags");
    let names = table
        .as_ref()
        .and_then(|table| table.get("tags"))
        .and_then(Value::as_array);
    let names = names.into_iter().flatten().filter_map(Value::as_str);
    TagRegistry::new(names)
        .map(|registry| registry.names().map(str::to_string).collect())
        .unwrap_or_default()
}

pub(super) fn validate_tags(
    project: &Path,
    component: &str,
    value: &Value,
) -> Result<(), super::EditorStateError> {
    if !matches!(component, "Tags" | "acacia.core.Tags") {
        return Ok(());
    }
    let registered = registered_tags(project);
    let mut used = std::collections::BTreeSet::new();
    for value in value
        .get("names")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = value.as_str() else {
            return Err(super::field_values::invalid_component_input(
                component,
                "names",
                "",
                "tag names must be strings",
            ));
        };
        if !registered.iter().any(|tag| tag == name) || !used.insert(name) {
            return Err(super::field_values::invalid_component_input(
                component,
                "names",
                name,
                "choose a registered tag once",
            ));
        }
    }
    Ok(())
}

fn rewrite_tag_value(
    value: &mut Value,
    old: &str,
    new: &str,
    id: &str,
    field_id: &str,
) -> Result<(), super::EditorStateError> {
    match value {
        Value::Table(table) => rewrite_tag_table(table, old, new, id, field_id)?,
        Value::Array(values) => {
            for value in values {
                rewrite_tag_value(value, old, new, id, field_id)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn rewrite_tags(
    components: &mut acacia_binary::Table,
    old: &str,
    new: &str,
) -> Result<(), super::EditorStateError> {
    let key = acacia_api_desc::DescriptorKey::new("acacia.core.Tags").unwrap();
    let id = key.descriptor_id().to_string();
    let field_id = acacia_api_desc::FieldId::from_component_field(&key, "names").to_string();
    rewrite_tag_table(components, old, new, &id, &field_id)
}

fn rewrite_tag_table(
    components: &mut acacia_binary::Table,
    old: &str,
    new: &str,
    id: &str,
    field_id: &str,
) -> Result<(), super::EditorStateError> {
    for (component, value) in components.iter_mut() {
        let field = if component == id {
            value
                .as_table_mut()
                .and_then(|table| table.get_mut("fields"))
                .and_then(Value::as_table_mut)
                .and_then(|fields| fields.get_mut(field_id))
        } else if matches!(component.as_str(), "Tags" | "acacia.core.Tags") {
            value
                .as_table_mut()
                .and_then(|table| table.get_mut("names"))
        } else {
            None
        };
        if let Some(names) = field.and_then(Value::as_array_mut) {
            rewrite_tag_names(names, component, old, new)?;
        } else {
            rewrite_tag_value(value, old, new, id, field_id)?;
        }
    }
    Ok(())
}

fn rewrite_tag_names(
    names: &mut [Value],
    component: &str,
    old: &str,
    new: &str,
) -> Result<(), super::EditorStateError> {
    let mut used = Vec::new();
    for value in names {
        let name = renamed_membership(value.as_str(), &mut used, old, new).map_err(|message| {
            super::field_values::invalid_component_input(component, "names", old, message)
        })?;
        *value = Value::String(name);
    }
    Ok(())
}

fn renamed_membership(
    name: Option<&str>,
    used: &mut Vec<String>,
    old: &str,
    new: &str,
) -> Result<String, &'static str> {
    let name = name.ok_or("tag names must be strings")?;
    let renamed = acacia_project::classification::renamed_tag(name, old, new);
    if renamed.is_some() && new.is_empty() {
        return Err("tag is used in the open world or a cached instance");
    }
    let name = renamed.unwrap_or_else(|| name.to_string());
    if used.contains(&name) {
        return Err("rename would duplicate a tag membership");
    }
    used.push(name.clone());
    Ok(name)
}

fn rewrite_source(
    file: &mut acacia_node::NodeFile,
    old: &str,
    new: &str,
) -> Result<(), super::EditorStateError> {
    for node in &mut file.nodes {
        rewrite_tags(&mut node.components, old, new)?;
        if let Some(overrides) = &mut node.overrides {
            rewrite_tags(overrides, old, new)?;
        }
    }
    Ok(())
}

impl super::EditorState {
    pub(crate) fn prepare_tag_setting_edit(
        &self,
        transaction_id: crate::EditorTransactionId,
        label: &str,
        old: Option<&str>,
        new: &str,
    ) -> Result<impl FnOnce(&mut Self), super::EditorStateError> {
        let mut command = super::command_state::EditorCommand::Settings {
            transaction_id,
            label: label.to_string(),
        };
        if let Some(old) = old.filter(|old| *old != new) {
            let before = self.current_world_state();
            let mut after = before.clone();
            for node in after.nodes.iter_mut() {
                rewrite_tags(&mut node.components, old, new)?;
                if let Some(overrides) = &mut node.overrides {
                    rewrite_tags(overrides, old, new)?;
                }
                node.refresh_inspector_fields();
            }
            for node in &self.expanded_nodes {
                rewrite_tags(&mut node.components.clone(), old, new)?;
            }
            let sources_before = self.node_asset_sources.clone();
            let mut sources_after = sources_before.clone();
            for source in sources_after.values_mut() {
                rewrite_source(source, old, new)?;
            }
            if !new.is_empty() {
                command = super::command_state::EditorCommand::TagRename {
                    transaction_id,
                    label: label.to_string(),
                    before,
                    after,
                    sources_before,
                    sources_after,
                };
            }
        }
        Ok(move |state: &mut Self| state.execute_command(command))
    }
}

pub(super) fn collision_presets(project: &Path) -> acacia_binary::Table {
    read_settings_table(project, acacia_app::SettingsScope::Project, "collision")
        .and_then(|table| table.get("presets").and_then(Value::as_table).cloned())
        .unwrap_or_default()
}
pub(super) fn collider_component(component: &str) -> bool {
    matches!(
        component,
        "ColliderProps2D"
            | "ColliderProps3D"
            | "acacia.physics2d.ColliderProps2D"
            | "acacia.physics3d.ColliderProps3D"
    )
}
impl super::EditorState {
    fn classification_table(
        &self,
        node_id: &str,
        component: &str,
    ) -> Result<acacia_binary::Table, super::EditorStateError> {
        self.expanded_nodes
            .iter()
            .chain(self.nodes.iter())
            .find(|node| node.id == node_id)
            .and_then(|node| node.components.get(component))
            .and_then(Value::as_table)
            .cloned()
            .ok_or_else(|| {
                super::field_values::invalid_component_input(
                    component,
                    "",
                    "",
                    "component is missing",
                )
            })
    }
    fn set_classification_value(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        value: Value,
    ) -> Result<(), super::EditorStateError> {
        if let Some(meta) = self.expansion.get(node_id).cloned() {
            return self.set_instance_override_value(&meta, component, field, value);
        }
        let before = self.current_world_state();
        let mut after = before.clone();
        let node = after
            .nodes
            .iter_mut()
            .find(|node| node.id == node_id)
            .ok_or_else(|| super::EditorStateError::InvalidNodeId(node_id.to_string()))?;
        super::component_tables::ensure_component_table(&mut node.components, component)
            .insert(field.to_string(), value);
        node.refresh_inspector_fields();
        if before != after {
            self.execute_command(super::command_state::EditorCommand::World {
                transaction_id: crate::EditorTransactionId::new(),
                label: format!("Edit {component}.{field}"),
                before,
                after,
            });
        }
        Ok(())
    }
    pub(super) fn edit_classification_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        input: &str,
    ) -> Option<Result<(), super::EditorStateError>> {
        if matches!(component, "Tags" | "acacia.core.Tags") {
            return Some((|| {
                let mut table = self.classification_table(node_id, component)?;
                let index = field
                    .strip_prefix("names[")
                    .and_then(|tail| tail.strip_suffix(']'))
                    .and_then(|index| index.parse::<usize>().ok())
                    .ok_or_else(|| {
                        super::field_values::invalid_component_input(
                            component,
                            field,
                            input,
                            "invalid tag slot",
                        )
                    })?;
                let array = table
                    .get_mut("names")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| {
                        super::field_values::invalid_component_input(
                            component,
                            field,
                            input,
                            "missing tag list",
                        )
                    })?;
                let slot = array.get_mut(index).ok_or_else(|| {
                    super::field_values::invalid_component_input(
                        component,
                        field,
                        input,
                        "tag slot is out of bounds",
                    )
                })?;
                *slot = Value::String(input.to_string());
                validate_tags(
                    Path::new(&self.project_path),
                    component,
                    &Value::Table(table.clone()),
                )?;
                self.set_classification_value(
                    node_id,
                    component,
                    "names",
                    table.remove("names").unwrap(),
                )
            })());
        }
        if !collider_component(component)
            || !(field == "__collision_preset" || field.starts_with("filter."))
        {
            return None;
        }
        Some((|| {
            let table = self.classification_table(node_id, component)?;
            let mut filter = table
                .get("filter")
                .and_then(Value::as_table)
                .cloned()
                .unwrap_or_else(|| {
                    [
                        ("membership".to_string(), Value::Integer(1)),
                        ("mask".to_string(), Value::Integer(u32::MAX.into())),
                    ]
                    .into_iter()
                    .collect()
                });
            if field == "__collision_preset" {
                if input == "Custom" {
                    return Ok(());
                }
                filter = collision_presets(Path::new(&self.project_path))
                    .get(input)
                    .and_then(Value::as_table)
                    .cloned()
                    .ok_or_else(|| {
                        super::field_values::invalid_component_input(
                            component,
                            field,
                            input,
                            "unknown collision preset",
                        )
                    })?;
            } else {
                let key = field.strip_prefix("filter.").unwrap();
                if !matches!(key, "membership" | "mask") {
                    return Err(super::field_values::invalid_component_input(
                        component,
                        field,
                        input,
                        "unknown collision filter field",
                    ));
                }
                let bits = input.parse::<u32>().map_err(|_| {
                    super::field_values::invalid_component_input(
                        component,
                        field,
                        input,
                        "expected a 32-bit unsigned mask",
                    )
                })?;
                filter.insert(key.to_string(), Value::Integer(bits.into()));
            }
            self.set_classification_value(node_id, component, "filter", Value::Table(filter))
        })())
    }
    pub(super) fn edit_tag_array(
        &mut self,
        node_id: &str,
        component: &str,
        op: super::field_path::ComponentArrayOp,
    ) -> Result<(), super::EditorStateError> {
        use super::field_path::ComponentArrayOp;
        let mut table = self.classification_table(node_id, component)?;
        let values = table
            .entry("names".to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let array = values.as_array_mut().ok_or_else(|| {
            super::field_values::invalid_component_input(
                component,
                "names",
                "",
                "expected a tag list",
            )
        })?;
        match op {
            ComponentArrayOp::Insert => {
                let name = registered_tags(Path::new(&self.project_path))
                    .into_iter()
                    .find(|name| {
                        !array
                            .iter()
                            .any(|value| value.as_str() == Some(name.as_str()))
                    })
                    .ok_or_else(|| {
                        super::field_values::invalid_component_input(
                            component,
                            "names",
                            "",
                            "register another tag in Project Settings before adding it",
                        )
                    })?;
                array.push(Value::String(name));
            }
            ComponentArrayOp::Remove(index) if index < array.len() => {
                array.remove(index);
            }
            ComponentArrayOp::Move { from, to } if from < array.len() && to < array.len() => {
                let value = array.remove(from);
                array.insert(to, value);
            }
            _ => {
                return Err(super::field_values::invalid_component_input(
                    component,
                    "names",
                    "",
                    "invalid tag slot",
                ))
            }
        }
        self.set_classification_value(node_id, component, "names", table.remove("names").unwrap())
    }
}

#[cfg(test)]
#[path = "../tests/state/classification.rs"]
mod tests;

#[cfg(kani)]
#[path = "../proofs/classification.rs"]
mod proofs;
