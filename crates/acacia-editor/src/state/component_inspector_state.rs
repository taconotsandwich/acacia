use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use acacia_api_desc::{FieldDescriptor, FieldType};

use super::FieldHints;
use super::field_display::{format_component_field, format_component_value, raw_number_field, raw_number_value};
use super::inspector::{InspectorField, InspectorSection};
use super::inspector_rows::raw_component_rows;
use super::reference_field_commands::{
    DescriptorOwnerKind, EditorReferenceRole, reference_role_display, reference_role_option_values,
    reference_role_variants, role_path_belongs_to_root,
};
use super::{
    DISABLED_COMPONENT_KEY, EditorState, Node, asset_type_for_field, editor_kind_for_descriptor_field,
    editor_kind_for_field, field_label, is_unsettable_table, ordered, place_in_foldouts, reference_picker_display,
    reference_type_option_values, resolve_layer_names, unsettable_display, unsettable_enum_picker,
    unsettable_table_picker,
};

pub(super) struct DescriptorFieldRender<'a> {
    pub(super) owner_kind: DescriptorOwnerKind,
    pub(super) owner_name: &'a str,
    pub(super) group: &'a str,
    pub(super) node: &'a Node,
    pub(super) shown: &'a [&'a FieldDescriptor],
    pub(super) reference_roles: &'a [EditorReferenceRole],
    pub(super) reference_collection_paths: &'a [String],
    pub(super) baseline_reference_roles: &'a [EditorReferenceRole],
    pub(super) expand_arrays: bool,
}

impl EditorState {
    /// One Inspector section per attached component, built from that
    /// component's own rows: a component with no editor-visible field is a
    /// header with no rows.
    pub(super) fn component_inspector_sections(&self, node: &Node) -> Vec<InspectorSection> {
        let mut sections = Vec::new();
        for (component_name, component_value) in &node.components {
            if component_name == DISABLED_COMPONENT_KEY {
                continue;
            }
            let Some(descriptor) = self.find_component_descriptor(component_name) else {
                sections.push(InspectorSection::component(
                    component_name,
                    component_name,
                    raw_component_rows(component_name, component_value),
                    &self.collapsed_sections,
                ));
                continue;
            };

            let group = if descriptor.display_name.is_empty() {
                component_name.as_str()
            } else {
                descriptor.display_name.as_str()
            };
            let stored_table = component_value.as_table();
            let reference_roles = self.component_reference_roles(node, component_name).unwrap_or_default();
            let reference_collection_paths = self
                .component_reference_collection_paths(component_name)
                .unwrap_or_default();
            let baseline_reference_roles =
                self.baseline_owner_reference_roles(node, DescriptorOwnerKind::Component, component_name);
            let shown = ordered(descriptor.fields.iter().filter(|field| field.visibility.editor_visible));
            let is_tags = matches!(component_name.as_str(), "Tags" | "acacia.core.Tags");
            let mut fields = self.build_descriptor_inspector_fields(
                DescriptorFieldRender {
                    owner_kind: DescriptorOwnerKind::Component,
                    owner_name: component_name,
                    group,
                    node,
                    shown: &shown,
                    reference_roles: &reference_roles,
                    reference_collection_paths: &reference_collection_paths,
                    baseline_reference_roles: &baseline_reference_roles,
                    expand_arrays: !self.expansion.contains_key(&node.id) || is_tags,
                },
                |field| stored_table.and_then(|table| table.get(&field.name)).map(Cow::Borrowed),
                |element| {
                    if is_tags {
                        (
                            "enum",
                            super::classification_fields::registered_tags(Path::new(&self.project_path)),
                            true,
                        )
                    } else {
                        editor_kind_for_field(element)
                    }
                },
                |out, field, stored| {
                    if field.name == "filter" && super::classification_fields::collider_component(component_name) {
                        let presets = super::classification_fields::collision_presets(Path::new(&self.project_path));
                        let selected = presets
                            .iter()
                            .find(|(_, value)| Some(*value) == stored)
                            .map(|(name, _)| name.as_str())
                            .unwrap_or("Custom");
                        let mut row = InspectorField::new(group, "Preset", selected);
                        row.component = component_name.clone();
                        row.field_key = "__collision_preset".to_string();
                        row.editor_kind = "enum".to_string();
                        row.editable = true;
                        row.enum_variants = std::iter::once("Custom".to_string())
                            .chain(presets.keys().cloned())
                            .collect();
                        out.push(row);
                    }
                },
                |field, value| {
                    self.expansion
                        .get(&node.id)
                        .map(|meta| {
                            let baseline_stored = meta
                                .source_baseline_components
                                .get(component_name)
                                .and_then(acacia_binary::Value::as_table)
                                .and_then(|table| table.get(&field.name));
                            let baseline = reference_picker_display(
                                &field.ty,
                                &node.refs,
                                baseline_stored,
                                field.default_value.as_ref(),
                            )
                            .or_else(|| unsettable_display(field, baseline_stored))
                            .unwrap_or_else(|| {
                                format_component_field(&field.ty, baseline_stored, field.default_value.as_ref())
                            });
                            if baseline == value {
                                (false, None)
                            } else {
                                (true, Some(baseline))
                            }
                        })
                        .unwrap_or((false, None))
                },
            );
            if let Some(meta) = self.expansion.get(&node.id) {
                for row in &mut fields {
                    let root = if is_tags {
                        Some("names")
                    } else if super::classification_fields::collider_component(component_name)
                        && (row.field_key.starts_with("filter.") || row.field_key == "__collision_preset")
                    {
                        Some("filter")
                    } else {
                        None
                    };
                    if let Some(root) = root {
                        let baseline = meta
                            .source_baseline_components
                            .get(component_name)
                            .and_then(|value| value.get(root));
                        let current = component_value.get(root);
                        row.is_overridden = current != baseline;
                        row.revert_value = row
                            .is_overridden
                            .then(|| baseline.map(ToString::to_string).unwrap_or_default());
                    } else if row.field_key.contains('.') && !row.editor_kind.starts_with("reference") {
                        row.editable = false;
                    }
                }
            }
            sections.push(InspectorSection::component(
                group,
                component_name,
                fields,
                &self.collapsed_sections,
            ));
        }
        sections
    }

    pub(super) fn baseline_owner_reference_roles(
        &self,
        node: &Node,
        kind: DescriptorOwnerKind,
        owner_name: &str,
    ) -> Vec<EditorReferenceRole> {
        self.expansion
            .get(&node.id)
            .map(|meta| {
                let mut baseline = node.clone();
                match kind {
                    DescriptorOwnerKind::Component => {
                        baseline.components = meta.source_baseline_components.clone();
                        baseline.refs = meta.source_baseline_refs.clone();
                        self.component_reference_roles(&baseline, owner_name)
                            .unwrap_or_default()
                    }
                    DescriptorOwnerKind::Script => {
                        baseline.scripts = meta.source_baseline_scripts.clone();
                        baseline.refs = meta.source_baseline_refs.clone();
                        self.script_reference_roles(&baseline, owner_name).unwrap_or_default()
                    }
                }
            })
            .unwrap_or_default()
    }

    pub(super) fn build_descriptor_inspector_fields<'a>(
        &self,
        render: DescriptorFieldRender<'a>,
        stored_for: impl Fn(&FieldDescriptor) -> Option<Cow<'a, acacia_binary::Value>>,
        array_element_editor: impl Fn(&FieldType) -> (&'static str, Vec<String>, bool),
        mut on_table: impl FnMut(&mut Vec<InspectorField>, &FieldDescriptor, Option<&acacia_binary::Value>),
        scalar_override: impl Fn(&FieldDescriptor, &str) -> (bool, Option<String>),
    ) -> Vec<InspectorField> {
        let is_script = render.owner_kind.is_script();
        let node = render.node;
        let baseline_refs = meta_refs(self, node);
        let mut fields = Vec::new();
        for &field in render.shown {
            let stored_cow = stored_for(field);
            let stored = stored_cow.as_deref();
            let value = reference_picker_display(&field.ty, &node.refs, stored, field.default_value.as_ref())
                .or_else(|| unsettable_display(field, stored).filter(|_| !is_script))
                .unwrap_or_else(|| format_component_field(&field.ty, stored, field.default_value.as_ref()));
            let name = field_label(field);
            let (editor_kind, mut enum_variants, editable) = editor_kind_for_descriptor_field(field);
            let mut option_values = reference_type_option_values(&field.ty);
            if !is_script && let Some((labels, values)) = unsettable_enum_picker(field) {
                enum_variants = labels;
                option_values = values;
            }
            if editor_kind == "flags" {
                enum_variants = resolve_layer_names(Path::new(&self.project_path), field);
            }

            if field.ty.contains_reference() {
                let roles = render
                    .reference_roles
                    .iter()
                    .filter(|role| role_belongs_to_root(role, &field.name))
                    .collect::<Vec<_>>();
                let had_roles = !roles.is_empty();
                let mut collection_counts = reference_collection_counts(&roles);
                for path in render
                    .reference_collection_paths
                    .iter()
                    .filter(|path| role_path_belongs_to_root(path, &field.name))
                {
                    collection_counts.entry(path.clone()).or_insert(0);
                }
                if let FieldType::Array { .. } = &field.ty {
                    let count = stored.and_then(acacia_binary::Value::as_array).map_or(0, Vec::len);
                    fields.push(InspectorField {
                        group: render.group.to_string(),
                        name: name.to_string(),
                        value: count.to_string(),
                        raw_value: String::new(),
                        editable: true,
                        field_key: field.name.clone(),
                        component: render.owner_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        option_values: Vec::new(),
                        is_script,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type: None,
                        hints: FieldHints::of(field),
                    });
                }
                for (collection_path, count) in collection_counts
                    .iter()
                    .filter(|(collection_path, _)| collection_path.as_str() != field.name)
                {
                    fields.push(InspectorField {
                        group: render.group.to_string(),
                        name: collection_path.clone(),
                        value: count.to_string(),
                        raw_value: String::new(),
                        editable: true,
                        field_key: collection_path.clone(),
                        component: render.owner_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        option_values: Vec::new(),
                        is_script,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type: None,
                        hints: FieldHints::of(field),
                    });
                }
                for role in roles {
                    let baseline_role = render
                        .baseline_reference_roles
                        .iter()
                        .find(|baseline| baseline.path == role.path);
                    let current_value = reference_role_display(role, &node.refs);
                    let baseline_value = baseline_role.map(|baseline| reference_role_display(baseline, baseline_refs));
                    let is_overridden = baseline_role.is_some_and(|baseline| {
                        baseline.target != role.target
                            || reference_entry_type(&node.refs, role.target)
                                != reference_entry_type(baseline_refs, baseline.target)
                    });
                    fields.push(InspectorField {
                        group: render.group.to_string(),
                        name: reference_role_label(role, &field.name, name),
                        value: current_value,
                        raw_value: String::new(),
                        editable: true,
                        field_key: role.path.clone(),
                        component: render.owner_name.to_string(),
                        editor_kind: "reference-type".to_string(),
                        enum_variants: reference_role_variants(role),
                        option_values: reference_role_option_values(role),
                        is_script,
                        is_overridden,
                        revert_value: baseline_value,
                        array_index: reference_role_array_index(&role.path),
                        fixed_size: false,
                        asset_type: None,
                        hints: FieldHints::of(field),
                    });
                }
                if had_roles || matches!(&field.ty, FieldType::Array { .. }) {
                    continue;
                }
            }

            if let FieldType::Table { fields: children } = &field.ty {
                on_table(&mut fields, field, stored);
                let unsettable = !is_script && is_unsettable_table(field);
                if unsettable {
                    let (is_overridden, revert_value) = scalar_override(field, &value);
                    let mut row = InspectorField::new(render.group, name, value);
                    row.component = render.owner_name.to_string();
                    row.field_key = field.name.clone();
                    row.editor_kind = "enum".to_string();
                    (row.enum_variants, row.option_values) = unsettable_table_picker();
                    row.editable = true;
                    row.is_overridden = is_overridden;
                    row.revert_value = revert_value;
                    row.hints = FieldHints::of(field);
                    fields.push(row);
                }
                append_table_fields(
                    &mut fields,
                    TableRows {
                        group: render.group,
                        component: render.owner_name,
                        project: Path::new(&self.project_path),
                        is_script,
                        unset: unsettable && stored.is_none(),
                    },
                    &field.name,
                    children,
                    stored,
                );
                continue;
            }

            if let FieldType::Array { element } = &field.ty {
                let (elem_kind, elem_variants, elem_editable) = array_element_editor(element);
                if elem_editable && !element.contains_reference() && render.expand_arrays {
                    let elements = stored.and_then(acacia_binary::Value::as_array);
                    let count = elements.map(Vec::len).unwrap_or(0);
                    fields.push(InspectorField {
                        group: render.group.to_string(),
                        name: name.to_string(),
                        value: count.to_string(),
                        raw_value: String::new(),
                        editable: true,
                        field_key: field.name.clone(),
                        component: render.owner_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        option_values: Vec::new(),
                        is_script,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type: None,
                        hints: FieldHints::of(field),
                    });
                    if let Some(items) = elements {
                        for (index, item) in items.iter().enumerate() {
                            fields.push(InspectorField {
                                group: render.group.to_string(),
                                name: format!("[{index}]"),
                                value: format_component_value(element, item),
                                raw_value: raw_number_value(element, item),
                                editable: elem_editable,
                                field_key: format!("{}[{index}]", field.name),
                                component: render.owner_name.to_string(),
                                editor_kind: elem_kind.to_string(),
                                enum_variants: elem_variants.clone(),
                                option_values: Vec::new(),
                                is_script,
                                is_overridden: false,
                                revert_value: None,
                                array_index: index as i32,
                                fixed_size: false,
                                asset_type: asset_type_for_field(element),
                                hints: FieldHints::of(field),
                            });
                        }
                    }
                    continue;
                }
            }

            let (is_overridden, revert_value) = scalar_override(field, &value);
            fields.push(InspectorField {
                group: render.group.to_string(),
                name: name.to_string(),
                value,
                raw_value: raw_number_field(&field.ty, stored, field.default_value.as_ref()),
                editable,
                field_key: field.name.clone(),
                component: render.owner_name.to_string(),
                editor_kind: editor_kind.to_string(),
                enum_variants,
                option_values,
                is_script,
                is_overridden,
                revert_value,
                array_index: -1,
                fixed_size: false,
                asset_type: asset_type_for_field(&field.ty),
                hints: FieldHints::of(field),
            });
        }
        place_in_foldouts(&mut fields, render.shown);
        fields
    }
}

fn role_belongs_to_root(role: &EditorReferenceRole, root: &str) -> bool {
    role_path_belongs_to_root(&role.path, root)
}

fn reference_role_label(role: &EditorReferenceRole, root: &str, root_label: &str) -> String {
    if role.path == root {
        root_label.to_string()
    } else {
        role.path.clone()
    }
}

fn reference_entry_type(refs: &acacia_node::SerializedReferenceTable, rid: u64) -> Option<u64> {
    (rid != 0)
        .then(|| refs.get(rid).map(acacia_node::SerializedReferenceEntry::type_id))
        .flatten()
}

fn reference_role_array_index(path: &str) -> i32 {
    path.find('[')
        .and_then(|open| path.get(open + 1..)?.split_once(']')?.0.parse::<i32>().ok())
        .unwrap_or(-1)
}

fn reference_collection_counts(roles: &[&EditorReferenceRole]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::<String, usize>::new();
    for role in roles {
        let Some(open) = role.path.find('[') else {
            continue;
        };
        let Some((index, _)) = role.path.get(open + 1..).and_then(|tail| tail.split_once(']')) else {
            continue;
        };
        let Ok(index) = index.parse::<usize>() else {
            continue;
        };
        counts
            .entry(role.path[..open].to_string())
            .and_modify(|count| *count = (*count).max(index + 1))
            .or_insert(index + 1);
    }
    counts
}

fn meta_refs<'a>(state: &'a EditorState, node: &'a Node) -> &'a acacia_node::SerializedReferenceTable {
    state
        .expansion
        .get(&node.id)
        .map(|meta| &meta.source_baseline_refs)
        .unwrap_or(&node.refs)
}

/// What the rows of one table field share.
#[derive(Clone, Copy)]
pub(super) struct TableRows<'a> {
    pub(super) group: &'a str,
    pub(super) component: &'a str,
    pub(super) project: &'a Path,
    pub(super) is_script: bool,
    /// The table is a group of settings its component leaves unset: its
    /// rows show no value, since none of the group's own defaults is in use.
    pub(super) unset: bool,
}

pub(super) fn append_table_fields(
    out: &mut Vec<InspectorField>,
    rows: TableRows<'_>,
    path: &str,
    fields: &[FieldDescriptor],
    stored: Option<&acacia_binary::Value>,
) {
    for field in ordered(fields.iter().filter(|field| field.visibility.editor_visible)) {
        let key = format!("{path}.{}", field.name);
        let value = stored.and_then(|value| value.get(&field.name));
        if let FieldType::Table { fields } = &field.ty {
            append_table_fields(out, rows, &key, fields, value);
            continue;
        }
        let (kind, mut variants, editable) = editor_kind_for_descriptor_field(field);
        let mut option_values = Vec::new();
        if !rows.is_script
            && let Some((labels, values)) = unsettable_enum_picker(field)
        {
            variants = labels;
            option_values = values;
        }
        if kind == "flags" {
            variants = resolve_layer_names(rows.project, field);
        }
        let unset_enum = unsettable_display(field, value).filter(|_| !rows.is_script);
        let mut row = InspectorField::new(rows.group, field_label(field), "");
        if let Some(label) = unset_enum {
            row.value = label;
        } else if !rows.unset {
            row.value = format_component_field(&field.ty, value, field.default_value.as_ref());
            row.raw_value = raw_number_field(&field.ty, value, field.default_value.as_ref());
        }
        row.component = rows.component.to_string();
        row.field_key = key;
        row.editor_kind = kind.to_string();
        row.enum_variants = variants;
        row.option_values = option_values;
        row.editable = editable;
        row.is_script = rows.is_script;
        row.hints = FieldHints::of(field);
        row.asset_type = asset_type_for_field(&field.ty);
        out.push(row);
    }
}
