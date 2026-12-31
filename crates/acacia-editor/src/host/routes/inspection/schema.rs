use std::collections::HashMap;

use acacia_api_desc::{ComponentDescriptor, FieldDescriptor, FieldType};

use crate::{
    host::values::object,
    state::{
        EditorPanelSnapshot, FieldHints, Node, field_label, is_unsettable, is_unsettable_enum, map_foldouts, ordered,
    },
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

#[path = "schema/value.rs"]
mod value;
pub(super) use value::{
    is_structured_property_value, property_reference_value, property_value_for_component_field,
    property_value_for_field, property_value_to_edit_string, property_value_to_field_value,
    property_value_to_reference_type,
};

/// Resolve a component by any of the names the wire accepts, against the
/// descriptor list a panel snapshot carries.
pub(super) fn component_descriptor<'a>(
    descriptors: &'a [ComponentDescriptor],
    component: &str,
) -> Option<&'a ComponentDescriptor> {
    descriptors.iter().find(|descriptor| {
        descriptor.name == component
            || descriptor.key.as_str() == component
            || descriptor.id.to_string() == component
            || (!descriptor.display_name.is_empty() && descriptor.display_name == component)
    })
}

pub(super) fn missing_component_manifest_response() -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        "No component descriptor manifest is loaded.",
    )
}

pub(super) fn attached_component_descriptors<'a>(
    node: &Node,
    descriptors: &'a [ComponentDescriptor],
) -> Vec<&'a ComponentDescriptor> {
    node.components
        .keys()
        .filter_map(|component| component_descriptor(descriptors, component))
        .collect()
}

fn component_table<'a>(
    components: &'a acacia_binary::Table,
    descriptors: &[ComponentDescriptor],
    descriptor: &ComponentDescriptor,
) -> Option<&'a acacia_binary::Table> {
    if let Some(table) = components
        .get(&descriptor.name)
        .and_then(acacia_binary::Value::as_table)
    {
        return Some(table);
    }
    components.iter().find_map(|(name, value)| {
        component_descriptor(descriptors, name)
            .filter(|candidate| candidate.id == descriptor.id)
            .and_then(|_| value.as_table())
    })
}

pub(super) fn inspector_context_value(snapshot: &EditorPanelSnapshot, targets: &[String]) -> EditorHostValue {
    let target_values = EditorHostValue::List(targets.iter().cloned().map(EditorHostValue::String).collect());
    let target_nodes: Vec<&Node> = targets
        .iter()
        .filter_map(|target| snapshot.nodes.iter().find(|node| node.id == *target))
        .map(|node| &**node)
        .collect();
    if target_nodes.is_empty() || target_nodes.len() != targets.len() {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
            ("revision", EditorHostValue::U64(snapshot.nodes.revision())),
        ]);
    }
    let (first_node, rest_nodes) = target_nodes.split_first().expect("non-empty targets checked above");
    let mut seen_ids = std::collections::HashSet::new();
    let shared_descriptors = attached_component_descriptors(first_node, &snapshot.component_descriptors)
        .into_iter()
        .filter(|descriptor| seen_ids.insert(descriptor.id))
        .filter(|descriptor| {
            rest_nodes
                .iter()
                .all(|node| component_table(&node.components, &snapshot.component_descriptors, descriptor).is_some())
        });
    let component_states = shared_descriptors
        .map(|descriptor| inspector_component_state_value(snapshot, &target_nodes, descriptor))
        .collect();
    object([
        ("nodes", target_values),
        ("components", EditorHostValue::List(component_states)),
        ("revision", EditorHostValue::U64(snapshot.nodes.revision())),
    ])
}

fn inspector_component_state_value(
    snapshot: &EditorPanelSnapshot,
    targets: &[&Node],
    descriptor: &ComponentDescriptor,
) -> EditorHostValue {
    let fields = ordered(descriptor.fields.iter().filter(|field| field.visibility.editor_visible));
    let mut foldouts = HashMap::new();
    map_foldouts(&mut foldouts, "", &[], &fields);
    let properties = fields
        .into_iter()
        .map(|field| {
            let values = targets
                .iter()
                .map(|node| {
                    let table = component_table(&node.components, &snapshot.component_descriptors, descriptor);
                    property_value_for_component_field(
                        &field.ty,
                        table.and_then(|table| table.get(&field.name)),
                        field.default_value.as_ref(),
                        Some(&node.refs),
                    )
                })
                .collect::<Vec<_>>();
            let first = values.first().cloned().unwrap_or_else(|| {
                property_value_for_component_field(&field.ty, None, field.default_value.as_ref(), None)
            });
            let has_multiple_values = values.iter().any(|value| value != &first);
            // A property is overridden if any target's effective value differs
            // from its node_asset baseline (only set for node_asset-instance members).
            let is_overridden = targets.iter().any(|node| {
                let Some(baseline_components) = snapshot.instance_baselines.get(&node.id) else {
                    return false;
                };
                let Some(table) = component_table(&node.components, &snapshot.component_descriptors, descriptor) else {
                    return false;
                };
                let value = property_value_for_component_field(
                    &field.ty,
                    table.get(&field.name),
                    field.default_value.as_ref(),
                    Some(&node.refs),
                );
                let baseline = property_value_for_component_field(
                    &field.ty,
                    component_table(baseline_components, &snapshot.component_descriptors, descriptor)
                        .and_then(|baseline| baseline.get(&field.name)),
                    field.default_value.as_ref(),
                    Some(&node.refs),
                );
                value != baseline
            });
            object([
                (
                    "schema",
                    property_schema_value(field, foldouts.get(&field.name).map(Vec::as_slice), true),
                ),
                ("value", first),
                ("hasMultipleValues", has_multiple_values.into()),
                ("isOverridden", is_overridden.into()),
            ])
        })
        .collect();
    let mut component_state = vec![
        ("schema", component_schema_value(descriptor)),
        ("properties", EditorHostValue::List(properties)),
    ];
    if descriptor.enableable {
        let enabled = targets.iter().all(|node| {
            component_table(&node.components, &snapshot.component_descriptors, descriptor)
                .map(acacia_node::component_table_enabled)
                .unwrap_or(true)
        });
        component_state.push(("enabled", enabled.into()));
    }
    object(component_state)
}

pub(super) fn component_schema_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    let fields = ordered(descriptor.fields.iter().filter(|field| field.visibility.editor_visible));
    let mut foldouts = HashMap::new();
    map_foldouts(&mut foldouts, "", &[], &fields);
    object([
        ("componentType", component_type_ref_value(descriptor)),
        ("displayName", component_display_name(descriptor).to_string().into()),
        ("source", "Generated".into()),
        ("allowMultiple", false.into()),
        (
            "properties",
            EditorHostValue::List(
                fields
                    .into_iter()
                    .map(|field| property_schema_value(field, foldouts.get(&field.name).map(Vec::as_slice), true))
                    .collect(),
            ),
        ),
    ])
}

fn component_type_ref_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("stableId", descriptor.key.as_str().to_string().into()),
        ("displayName", component_display_name(descriptor).to_string().into()),
    ])
}

fn component_display_name(descriptor: &ComponentDescriptor) -> &str {
    if descriptor.display_name.is_empty() {
        descriptor.name.as_str()
    } else {
        descriptor.display_name.as_str()
    }
}

pub(super) fn property_schema_value(
    field: &FieldDescriptor,
    foldout: Option<&[String]>,
    allow_unset: bool,
) -> EditorHostValue {
    let hints = FieldHints::of(field);
    let unsettable = allow_unset && is_unsettable(field);
    let unsettable_enum = allow_unset && is_unsettable_enum(field);
    let group = foldout
        .filter(|path| !path.is_empty())
        .map(|path| path.join("/").into())
        .unwrap_or(EditorHostValue::Null);
    let tooltip = if hints.tooltip.is_empty() {
        EditorHostValue::Null
    } else {
        hints.tooltip.into()
    };
    let min = hints
        .range
        .map(|range| EditorHostValue::F64(range.min))
        .unwrap_or(EditorHostValue::Null);
    let max = hints
        .range
        .map(|range| EditorHostValue::F64(range.max))
        .unwrap_or(EditorHostValue::Null);
    object([
        ("path", field.name.clone().into()),
        ("displayName", field_label(field).to_string().into()),
        ("kind", inspector_field_kind(&field.ty).into()),
        ("typeName", inspector_type_name(&field.ty).into()),
        ("source", "Generated".into()),
        ("isReadOnly", (!field_is_writable_via_inspector(&field.ty)).into()),
        (
            "isNullable",
            (matches!(&field.ty, FieldType::Reference { .. }) || unsettable).into(),
        ),
        ("group", group),
        ("tooltip", tooltip),
        ("min", min),
        ("max", max),
        ("options", property_options_value(&field.ty, unsettable_enum)),
    ])
}

fn inspector_field_kind(ty: &FieldType) -> &'static str {
    match ty {
        FieldType::Bool => "Bool",
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32
        | FieldType::U64 => "Int",
        FieldType::F32 | FieldType::F64 => "Float",
        FieldType::String => "String",
        FieldType::Vec2 => "Vector2",
        FieldType::Vec3 => "Vector3",
        FieldType::Vec4 => "Vector4",
        FieldType::Quat => "Quaternion",
        FieldType::Color => "Color",
        FieldType::Enum { .. } => "Enum",
        FieldType::AssetRef { .. } => "Asset",
        FieldType::EntityRef | FieldType::ComponentRef { .. } => "Node",
        FieldType::Reference { .. } => "Reference",
        FieldType::Table { .. } => "Table",
        FieldType::Array { .. } => "Array",
        FieldType::Bytes => "Bytes",
        FieldType::Custom { .. } => "Custom",
    }
}

fn inspector_type_name(ty: &FieldType) -> String {
    match ty {
        FieldType::Bool => "bool".to_string(),
        FieldType::I8 => "i8".to_string(),
        FieldType::I16 => "i16".to_string(),
        FieldType::I32 => "i32".to_string(),
        FieldType::I64 => "i64".to_string(),
        FieldType::U8 => "u8".to_string(),
        FieldType::U16 => "u16".to_string(),
        FieldType::U32 => "u32".to_string(),
        FieldType::U64 => "u64".to_string(),
        FieldType::F32 => "f32".to_string(),
        FieldType::F64 => "f64".to_string(),
        FieldType::String => "string".to_string(),
        FieldType::Vec2 => "Vector2".to_string(),
        FieldType::Vec3 => "Vector3".to_string(),
        FieldType::Vec4 => "Vector4".to_string(),
        FieldType::Quat => "Quaternion".to_string(),
        FieldType::Color => "Color".to_string(),
        FieldType::Enum { .. } => "enum".to_string(),
        FieldType::AssetRef { asset_type } => asset_type
            .as_ref()
            .map(|asset_type| asset_type.key.as_str().to_string())
            .unwrap_or_else(|| "Asset".to_string()),
        FieldType::EntityRef => "NodeRef".to_string(),
        FieldType::ComponentRef { component_type } => component_type.key.as_str().to_string(),
        FieldType::Reference { contract } => contract.declared_type.clone(),
        FieldType::Table { .. } => "Table".to_string(),
        FieldType::Array { element } => format!("Array<{}>", inspector_type_name(element)),
        FieldType::Bytes => "bytes".to_string(),
        FieldType::Custom { descriptor } => descriptor.key.as_str().to_string(),
    }
}

fn property_options_value(ty: &FieldType, unsettable_enum: bool) -> EditorHostValue {
    match ty {
        FieldType::Enum { variants, .. } => {
            let mut options = Vec::with_capacity(variants.len() + usize::from(unsettable_enum));
            if unsettable_enum {
                options.push(object([("value", "".into()), ("displayName", "Not set".into())]));
            }
            options.extend(variants.iter().map(|variant| {
                object([
                    ("value", variant.clone().into()),
                    ("displayName", variant.clone().into()),
                ])
            }));
            EditorHostValue::List(options)
        }
        FieldType::Reference { contract } => EditorHostValue::List(
            std::iter::once(object([
                ("value", "".into()),
                ("displayName", "Not set".into()),
                ("typeId", EditorHostValue::Null),
            ]))
            .chain(contract.implementers.iter().map(|implementer| {
                object([
                    ("value", implementer.full_name.clone().into()),
                    (
                        "displayName",
                        implementer
                            .full_name
                            .rsplit('.')
                            .next()
                            .unwrap_or(&implementer.full_name)
                            .to_string()
                            .into(),
                    ),
                    ("typeId", implementer.type_id.into()),
                ])
            }))
            .collect(),
        ),
        _ => EditorHostValue::List(Vec::new()),
    }
}

fn field_is_writable_via_inspector(ty: &FieldType) -> bool {
    !matches!(ty, FieldType::Bytes | FieldType::Custom { .. })
}
