use std::path::Path;

use acacia_api_desc::ComponentDescriptor;
use acacia_editor::state::{
    asset_type_for_field, editor_kind_for_descriptor_field, format_component_field,
    format_component_value, resolve_layer_names, AssetEntry, EditorPanelSnapshot, InspectorField,
    InspectorSection, Node, ScriptBehaviorEntry, SectionKind,
};
use slint::SharedString;

use crate::InspectorRow;

#[cfg(feature = "editor-package-acacia-ui")]
use super::asset_structure::css_structure_id_exists;
use super::{blank_inspector_row, inspector_row, section_header_row, InspectorOptions};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::authoring_source::{is_css_stylesheet_asset, read_css_asset_source};
use acacia_editor::authoring_source::{is_node_asset, read_node_asset_nodes};
use acacia_editor::presentation::hierarchy::preorder_indices;
use acacia_editor::presentation::options::component_display_name;

pub(super) fn node_asset_inspector_rows(
    snapshot: &EditorPanelSnapshot,
    requested_node_id: &str,
) -> Option<Vec<InspectorRow>> {
    let asset = node_asset_target_asset(snapshot)?;
    let nodes = match read_node_asset_nodes(&snapshot.project_path, asset) {
        Ok(nodes) => nodes,
        Err(message) => return Some(vec![node_asset_detail_row("Error", message.as_str())]),
    };
    let selected_id = if nodes.iter().any(|node| node.id == requested_node_id) {
        requested_node_id.to_string()
    } else {
        preorder_indices(&nodes)
            .first()
            .map(|index| nodes[*index].id.clone())
            .unwrap_or_default()
    };
    let node = nodes.iter().find(|node| node.id == selected_id)?;
    let parent = node.parent_id.as_deref().unwrap_or("Root");
    let order = node.order.to_string();
    let mut rows = vec![
        node_asset_edit_row(
            asset,
            node,
            "Local Node",
            "name",
            node.name.as_str(),
            "text",
        ),
        node_asset_detail_row("Id", node.id.as_str()),
        node_asset_detail_row("Kind", node.dimension.as_serialized_key()),
        node_asset_edit_row(
            asset,
            node,
            "Active",
            "active",
            if node.active { "true" } else { "false" },
            "bool",
        ),
        node_asset_detail_row("Parent", parent),
        node_asset_edit_row(asset, node, "Order", "order", order.as_str(), "int"),
        node_asset_detail_row("Components", node.components.len().to_string().as_str()),
        node_asset_detail_row("Scripts", node.scripts.len().to_string().as_str()),
    ];
    rows.extend(node_asset_component_rows(snapshot, node));
    rows.extend(node_asset_script_rows(snapshot, node));
    Some(rows)
}

pub(super) fn node_asset_target_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    match snapshot.inspector_target_type.as_str() {
        "asset" => snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.inspector_target_id && is_node_asset(asset)),
        _ => None,
    }
}

fn node_asset_detail_row(name: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("Asset Structure");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row
}

fn node_asset_edit_row(
    asset: &AssetEntry,
    node: &Node,
    name: &str,
    field: &str,
    value: &str,
    kind: &str,
) -> InspectorRow {
    let mut row = blank_inspector_row(match kind {
        "bool" => "node-asset-bool",
        "int" => "node-asset-int",
        _ => "node-asset-text",
    });
    row.group = SharedString::from("Asset Structure");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.editable = true;
    row.raw_value = SharedString::from(asset.id.as_str());
    row.component = SharedString::from(node.id.as_str());
    row.field_key = SharedString::from(field);
    row
}

fn node_asset_component_rows(snapshot: &EditorPanelSnapshot, node: &Node) -> Vec<InspectorRow> {
    let options = InspectorOptions::from_snapshot(snapshot);
    let mut rows = Vec::new();
    for (component_name, component_value) in &node.components {
        let descriptor = find_component_descriptor(snapshot, component_name);
        let title = descriptor
            .map(component_display_name)
            .filter(|name| !name.is_empty())
            .unwrap_or(component_name.as_str());
        let fields = match descriptor {
            Some(descriptor) => {
                descriptor_component_fields(snapshot, component_name, descriptor, component_value)
            }
            None => raw_value_fields(title, component_name, component_value, false),
        };
        rows.extend(read_only_section_rows(
            title,
            component_name,
            SectionKind::Component,
            fields,
            &options,
        ));
    }
    rows
}

fn node_asset_script_rows(snapshot: &EditorPanelSnapshot, node: &Node) -> Vec<InspectorRow> {
    let options = InspectorOptions::from_snapshot(snapshot);
    let mut rows = Vec::new();
    for (script_name, script_value) in &node.scripts {
        let Some(table) = script_value.as_table() else {
            rows.extend(read_only_section_rows(
                script_name,
                script_name,
                SectionKind::Script,
                vec![InspectorField::new(
                    script_name,
                    "Value",
                    value_display(script_value),
                )],
                &options,
            ));
            continue;
        };

        let fields = match find_script_behavior(snapshot, script_name) {
            Some(behavior) => descriptor_script_fields(snapshot, script_name, behavior, table),
            None => raw_value_table_fields(script_name, script_name, table, true),
        };
        rows.extend(read_only_section_rows(
            script_name,
            script_name,
            SectionKind::Script,
            fields,
            &options,
        ));
    }
    rows
}

fn find_component_descriptor<'a>(
    snapshot: &'a EditorPanelSnapshot,
    component_name: &str,
) -> Option<&'a ComponentDescriptor> {
    snapshot.component_descriptors.iter().find(|descriptor| {
        descriptor.name == component_name || descriptor.key.as_str() == component_name
    })
}

fn find_script_behavior<'a>(
    snapshot: &'a EditorPanelSnapshot,
    script_name: &str,
) -> Option<&'a ScriptBehaviorEntry> {
    snapshot
        .script_behaviors
        .iter()
        .find(|behavior| behavior.full_name == script_name)
}

fn descriptor_component_fields(
    snapshot: &EditorPanelSnapshot,
    component_name: &str,
    descriptor: &ComponentDescriptor,
    component_value: &acacia_binary::Value,
) -> Vec<InspectorField> {
    let group = component_display_name(descriptor).to_string();
    let stored_table = component_value.as_table();
    descriptor
        .fields
        .iter()
        .filter(|field| field.visibility.editor_visible)
        .map(|field| {
            let stored = stored_table.and_then(|table| table.get(&field.name));
            descriptor_field_row(
                snapshot,
                group.as_str(),
                component_name,
                field,
                stored,
                false,
            )
        })
        .collect()
}

fn descriptor_script_fields(
    snapshot: &EditorPanelSnapshot,
    script_name: &str,
    behavior: &ScriptBehaviorEntry,
    table: &acacia_binary::Table,
) -> Vec<InspectorField> {
    behavior
        .editor_visible_fields()
        .map(|field| {
            descriptor_field_row(
                snapshot,
                script_name,
                script_name,
                field,
                table.get(&field.name),
                true,
            )
        })
        .collect()
}

fn descriptor_field_row(
    snapshot: &EditorPanelSnapshot,
    group: &str,
    component: &str,
    field: &acacia_api_desc::FieldDescriptor,
    stored: Option<&acacia_binary::Value>,
    script: bool,
) -> InspectorField {
    let value = format_component_field(&field.ty, stored, field.default_value.as_ref());
    let name = if field.display_name.is_empty() {
        field.name.as_str()
    } else {
        field.display_name.as_str()
    };
    let (editor_kind, mut enum_variants, _editable) = editor_kind_for_descriptor_field(field);
    if editor_kind == "flags" {
        enum_variants = resolve_layer_names(Path::new(&snapshot.project_path), field);
    }

    let mut row = InspectorField::new(group, name, value);
    row.field_key = field.name.clone();
    row.component = component.to_string();
    row.editor_kind = editor_kind.to_string();
    row.enum_variants = enum_variants;
    row.is_script = script;
    row.asset_type = asset_type_for_field(&field.ty);
    row
}

fn raw_value_fields(
    group: &str,
    component: &str,
    value: &acacia_binary::Value,
    script: bool,
) -> Vec<InspectorField> {
    match value.as_table() {
        Some(table) => raw_value_table_fields(group, component, table, script),
        None => vec![raw_value_field(group, component, "Value", value, script)],
    }
}

fn raw_value_table_fields(
    group: &str,
    component: &str,
    table: &acacia_binary::Table,
    script: bool,
) -> Vec<InspectorField> {
    if table.is_empty() {
        return vec![InspectorField::new(
            group,
            "Fields",
            "No serialized fields.",
        )];
    }
    table
        .iter()
        .map(|(name, value)| raw_value_field(group, component, name, value, script))
        .collect()
}

fn raw_value_field(
    group: &str,
    component: &str,
    name: &str,
    value: &acacia_binary::Value,
    script: bool,
) -> InspectorField {
    let mut row = InspectorField::new(group, name, value_display(value));
    row.field_key = name.to_string();
    row.component = component.to_string();
    row.is_script = script;
    row
}

fn value_display(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::Array(items) => items
            .iter()
            .map(|item| format_component_value(&acacia_api_desc::FieldType::String, item))
            .collect::<Vec<_>>()
            .join(", "),
        acacia_binary::Value::Table(_) => value.to_string(),
        other => format_component_value(&acacia_api_desc::FieldType::String, other),
    }
}

fn read_only_section_rows(
    title: &str,
    component: &str,
    kind: SectionKind,
    fields: Vec<InspectorField>,
    options: &InspectorOptions,
) -> Vec<InspectorRow> {
    let section = InspectorSection {
        title: title.to_string(),
        component: component.to_string(),
        fold_key: format!("asset-structure/{component}"),
        kind,
        fields,
        is_modified: false,
        is_removable: false,
        enabled: true,
        collapsed: false,
    };
    let mut rows = vec![section_header_row(&section)];
    rows.extend(section.fields.iter().map(|field| {
        let mut row = inspector_row(field, options);
        row.editable = false;
        row
    }));
    rows
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn css_asset_inspector_rows(
    snapshot: &EditorPanelSnapshot,
    selected_structure_id: &str,
) -> Option<Vec<InspectorRow>> {
    let asset = css_asset_target_asset(snapshot)?;
    let (_source_file, css) = match read_css_asset_source(&snapshot.project_path, asset) {
        Ok(source) => source,
        Err(message) => return Some(vec![css_asset_note_row(asset, "Error", message.as_str())]),
    };
    let rules = acacia_editor::ui_document::stylesheet_rules(&css);
    let mut rows = Vec::new();
    rows.push(css_asset_note_row(
        asset,
        "Rules",
        rules.len().to_string().as_str(),
    ));
    if rules.is_empty() {
        rows.push(css_asset_note_row(asset, "Status", "No CSS rules found."));
        return Some(rows);
    }

    let selected_id = if css_structure_id_exists(&rules, selected_structure_id) {
        selected_structure_id.to_string()
    } else {
        "selector:0".to_string()
    };
    if let Some(rule_index) = selected_id
        .strip_prefix("selector:")
        .and_then(|value| value.parse::<usize>().ok())
    {
        if let Some(rule) = rules.get(rule_index) {
            rows.push(css_asset_field_row(
                asset,
                "Selector",
                format!("selector:{rule_index}").as_str(),
                rule.selector.as_str(),
            ));
            for (decl_index, declaration) in rule.declarations.iter().enumerate() {
                rows.push(css_asset_field_row(
                    asset,
                    declaration.property.as_str(),
                    format!("decl:{rule_index}:{decl_index}").as_str(),
                    declaration.value.as_str(),
                ));
            }
        }
    } else if let Some(rest) = selected_id.strip_prefix("decl:") {
        let mut parts = rest.split(':');
        let rule_index = parts.next().and_then(|value| value.parse::<usize>().ok())?;
        let decl_index = parts.next().and_then(|value| value.parse::<usize>().ok())?;
        let rule = rules.get(rule_index)?;
        let declaration = rule.declarations.get(decl_index)?;
        rows.push(css_asset_note_row(
            asset,
            "Selector",
            rule.selector.as_str(),
        ));
        rows.push(css_asset_field_row(
            asset,
            declaration.property.as_str(),
            format!("decl:{rule_index}:{decl_index}").as_str(),
            declaration.value.as_str(),
        ));
    }
    Some(rows)
}

#[cfg(feature = "editor-package-acacia-ui")]
fn css_asset_target_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    match snapshot.inspector_target_type.as_str() {
        "asset" => snapshot.assets.iter().find(|asset| {
            asset.id == snapshot.inspector_target_id && is_css_stylesheet_asset(asset)
        }),
        _ => None,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn css_asset_note_row(asset: &AssetEntry, name: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("none");
    row.group = SharedString::from("CSS Stylesheet");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.raw_value = SharedString::from(asset.id.as_str());
    row
}

#[cfg(feature = "editor-package-acacia-ui")]
fn css_asset_field_row(asset: &AssetEntry, name: &str, field: &str, value: &str) -> InspectorRow {
    let mut row = blank_inspector_row("css-stylesheet-field");
    row.group = SharedString::from("CSS Stylesheet");
    row.name = SharedString::from(name);
    row.value = SharedString::from(value);
    row.editable = true;
    row.raw_value = SharedString::from(asset.id.as_str());
    row.field_key = SharedString::from(field);
    row
}
