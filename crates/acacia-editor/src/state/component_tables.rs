use std::cell::OnceCell;

use acacia_api_desc::{ComponentDescriptor, DescriptorValue, FieldType};

use super::diagnostics::component_descriptor_matches_name;
use super::snapshot::EditorPanelSnapshot;
use super::{DISABLED_COMPONENT_KEY, Node, ScriptBehaviorEntry};

enum ResolvedComponent<'a> {
    Component(&'a ComponentDescriptor),
    Script(&'a ScriptBehaviorEntry),
    Unmanifested(&'a str),
}

/// Resolved lookup for one component or script across the nodes of an
/// [`EditorPanelSnapshot`]: resolves the manifest entry once per batch, caches
/// its default table lazily on the first matching node, and checks any node
/// without it via one map lookup and zero allocations.
pub struct ComponentValuesLookup<'a> {
    resolved: ResolvedComponent<'a>,
    defaults: OnceCell<acacia_binary::Table>,
}

impl<'a> ComponentValuesLookup<'a> {
    /// The authored values of the resolved component or script on `node`, with
    /// descriptor defaults overlaid by the node's stored table.
    pub fn values_for(&self, node: &Node) -> Option<acacia_binary::Table> {
        let stored = match self.resolved {
            ResolvedComponent::Component(descriptor) => node.components.get(&descriptor.name)?.as_table()?,
            ResolvedComponent::Script(behavior) => node
                .scripts
                .get(&behavior.full_name)
                .or_else(|| behavior.former_names.iter().find_map(|former| node.scripts.get(former)))?
                .as_table()?,
            ResolvedComponent::Unmanifested(name) => node
                .scripts
                .get(name)
                .or_else(|| node.components.get(name))?
                .as_table()?,
        };
        let defaults = match self.resolved {
            ResolvedComponent::Component(descriptor) => {
                Some(self.defaults.get_or_init(|| component_default_table(descriptor)))
            }
            ResolvedComponent::Script(behavior) => Some(self.defaults.get_or_init(|| seed_script_table(behavior))),
            ResolvedComponent::Unmanifested(_) => None,
        };
        Some(overlay_component_table(defaults, stored))
    }
}

impl EditorPanelSnapshot {
    /// Resolve `component` once against this snapshot's component descriptors
    /// and script behaviours so repeated per-node lookups do a single map
    /// lookup without rescanning manifests.
    pub fn component_values_lookup<'a>(&'a self, component: &'a str) -> ComponentValuesLookup<'a> {
        let resolved = if let Some(descriptor) = self
            .component_descriptors
            .iter()
            .find(|descriptor| component_descriptor_matches_name(descriptor, component))
        {
            ResolvedComponent::Component(descriptor)
        } else if let Some(behavior) = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.descriptor.key.as_str() == component || behavior.is_named(component))
        {
            ResolvedComponent::Script(behavior)
        } else {
            ResolvedComponent::Unmanifested(component)
        };
        ComponentValuesLookup {
            resolved,
            defaults: OnceCell::new(),
        }
    }
}

/// Overlay `stored` field values onto optional descriptor `defaults`.
pub(super) fn overlay_component_table(
    defaults: Option<&acacia_binary::Table>,
    stored: &acacia_binary::Table,
) -> acacia_binary::Table {
    let mut values = defaults.cloned().unwrap_or_default();
    values.extend(stored.iter().map(|(key, value)| (key.clone(), value.clone())));
    values
}

pub(super) fn ensure_component_table<'a>(
    components: &'a mut acacia_binary::Table,
    name: &str,
) -> &'a mut acacia_binary::Table {
    let entry = components
        .entry(name.to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
    if !entry.is_table() {
        *entry = acacia_binary::Value::Table(acacia_binary::Table::new());
    }
    entry
        .as_table_mut()
        .expect("component entry was just ensured to be a table")
}

pub(super) fn node_components_active(components: &acacia_binary::Table) -> bool {
    !components.contains_key(DISABLED_COMPONENT_KEY)
}

pub fn normalize_active_components(components: &mut acacia_binary::Table, active: bool) {
    if active {
        components.remove(DISABLED_COMPONENT_KEY);
    } else {
        components.insert(
            DISABLED_COMPONENT_KEY.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
}

/// The table a component stores at its defaults. A field that declares no
/// default is one the component leaves unset, so it is left out: the zero of
/// its type would be a value of its own, as a mass override of 0 is.
pub(super) fn component_default_table(descriptor: &ComponentDescriptor) -> acacia_binary::Table {
    descriptor
        .fields
        .iter()
        .filter(|field| field.visibility.serializable)
        .filter_map(|field| {
            let default = descriptor_value_to_toml_for_type(&field.default_value.as_ref()?.0, &field.ty)?;
            Some((
                field.name.clone(),
                acacia_node::normalize_component_field_value(&field.ty, &default),
            ))
        })
        .collect()
}

/// Build the initial TOML table written when a script is attached, seeded from
/// the behaviour's field descriptors. Only editor-visible fields that declare a
/// default are written; absent defaults render via field-type defaults later.
pub(super) fn seed_script_table(behavior: &ScriptBehaviorEntry) -> acacia_binary::Table {
    let mut table = acacia_binary::Table::new();
    for field in behavior.editor_visible_fields() {
        if let Some(value) = field
            .default_value
            .as_ref()
            .and_then(|value| script_descriptor_value_to_toml(&value.0, &field.ty))
        {
            table.insert(field.name.clone(), value);
        }
    }
    table
}

pub(super) fn descriptor_value_to_toml(value: &serde_json::Value) -> Option<acacia_binary::Value> {
    descriptor_value_to_toml_inner(value, None, false, false)
}

pub(super) fn descriptor_value_to_toml_for_type(
    value: &serde_json::Value,
    field_type: &FieldType,
) -> Option<acacia_binary::Value> {
    descriptor_value_to_toml_inner(value, Some(field_type), false, false)
}

/// What a field of an enum holds for its member at `index`: the value the enum
/// declares for it, or else the member's name.
pub(super) fn enum_member_value(variants: &[String], values: &[DescriptorValue], index: usize) -> acacia_binary::Value {
    values
        .get(index)
        .and_then(|value| descriptor_value_to_toml(&value.0))
        .unwrap_or_else(|| acacia_binary::Value::String(variants.get(index).cloned().unwrap_or_default()))
}

/// The member of the enum `ty` a field holding `value` stands for, when the
/// enum declares values.
pub(super) fn enum_member_name<'a>(ty: &'a FieldType, value: &acacia_binary::Value) -> Option<&'a str> {
    let FieldType::Enum { variants, values } = ty else {
        return None;
    };
    let index = values
        .iter()
        .position(|member| descriptor_value_to_toml(&member.0).as_ref() == Some(value))?;
    variants.get(index).map(String::as_str)
}

pub(super) fn script_descriptor_value_to_toml(
    value: &serde_json::Value,
    field_type: &FieldType,
) -> Option<acacia_binary::Value> {
    let converted = descriptor_value_to_toml_inner(
        value,
        Some(field_type),
        false,
        matches!(field_type, FieldType::Array { .. }),
    )?;
    Some(acacia_node::normalize_component_field_value(field_type, &converted))
}

fn descriptor_value_to_toml_inner(
    value: &serde_json::Value,
    field_type: Option<&FieldType>,
    nested: bool,
    preserve_nested_nulls: bool,
) -> Option<acacia_binary::Value> {
    match value {
        serde_json::Value::Null => (nested && preserve_nested_nulls).then(toml_null_marker),
        serde_json::Value::Bool(value) => Some(acacia_binary::Value::Boolean(*value)),
        serde_json::Value::Number(value) => {
            if matches!(field_type, Some(FieldType::F32 | FieldType::F64)) {
                value.as_f64().map(acacia_binary::Value::Float)
            } else {
                value
                    .as_i64()
                    .map(acacia_binary::Value::Integer)
                    .or_else(|| value.as_u64().map(acacia_binary::u64_to_value))
                    .or_else(|| value.as_f64().map(acacia_binary::Value::Float))
            }
        }
        serde_json::Value::String(value) => Some(acacia_binary::Value::String(value.clone())),
        serde_json::Value::Array(values) => {
            let element_type = match field_type {
                Some(FieldType::Array { element }) => Some(element.as_ref()),
                Some(FieldType::Vec2 | FieldType::Vec3 | FieldType::Vec4 | FieldType::Quat | FieldType::Color) => {
                    Some(&FieldType::F32)
                }
                _ => None,
            };
            Some(acacia_binary::Value::Array(
                values
                    .iter()
                    .filter_map(|value| {
                        descriptor_value_to_toml_inner(value, element_type, true, preserve_nested_nulls)
                    })
                    .collect(),
            ))
        }
        serde_json::Value::Object(values) => {
            let child_fields = match field_type {
                Some(FieldType::Table { fields }) => Some(fields.as_slice()),
                _ => None,
            };
            let mut table = acacia_binary::Table::new();
            for (key, value) in values {
                let child_type = child_fields
                    .and_then(|fields| fields.iter().find(|field| field.name == *key))
                    .map(|field| &field.ty);
                if let Some(value) = descriptor_value_to_toml_inner(value, child_type, true, preserve_nested_nulls) {
                    table.insert(key.clone(), value);
                }
            }
            Some(acacia_binary::Value::Table(table))
        }
    }
}

fn toml_null_marker() -> acacia_binary::Value {
    let mut marker = acacia_binary::Table::new();
    marker.insert("__acacia_null".to_owned(), acacia_binary::Value::Boolean(true));
    acacia_binary::Value::Table(marker)
}

#[cfg(test)]
#[path = "../tests/state/component_tables/mod.rs"]
mod tests;
