use std::collections::BTreeMap;
use std::path::Path;

use acacia_api_desc::FieldType;

use super::FieldHints;
use super::field_display::{
    format_component_field, format_component_value, raw_number_field, raw_number_value,
};
use super::inspector::{InspectorField, InspectorSection};
use super::inspector_rows::raw_component_rows;
use super::reference_field_commands::{
    EditorReferenceRole, reference_role_display, reference_role_option_values,
    reference_role_variants,
};
use super::{
    DISABLED_COMPONENT_KEY, EditorState, Node, asset_type_for_field,
    editor_kind_for_descriptor_field, editor_kind_for_field, field_label, ordered,
    place_in_foldouts, reference_picker_display, reference_type_option_values, resolve_layer_names,
};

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
            let mut fields = Vec::new();
            let stored_table = component_value.as_table();
            let reference_roles = self
                .component_reference_roles(node, component_name)
                .unwrap_or_default();
            let reference_collection_paths = self
                .component_reference_collection_paths(component_name)
                .unwrap_or_default();
            let baseline_reference_roles = self
                .expansion
                .get(&node.id)
                .map(|meta| {
                    let mut baseline = node.clone();
                    baseline.components = meta.source_baseline_components.clone();
                    baseline.refs = meta.source_baseline_refs.clone();
                    self.component_reference_roles(&baseline, component_name)
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let shown = ordered(
                descriptor
                    .fields
                    .iter()
                    .filter(|field| field.visibility.editor_visible),
            );
            for field in shown.iter().copied() {
                let stored = stored_table.and_then(|table| table.get(&field.name));
                let value = reference_picker_display(
                    &field.ty,
                    &node.refs,
                    stored,
                    field.default_value.as_ref(),
                )
                .unwrap_or_else(|| {
                    format_component_field(&field.ty, stored, field.default_value.as_ref())
                });
                let name = field_label(field);
                let (editor_kind, mut enum_variants, editable) =
                    editor_kind_for_descriptor_field(field);
                // A layer-mask row carries its 32 resolved layer names in
                // `enum_variants` so the checklist popup can label each bit; the
                // shell decodes the raw mask in `value` against them.
                if editor_kind == "flags" {
                    enum_variants = resolve_layer_names(Path::new(&self.project_path), field);
                }

                if field.ty.contains_reference() {
                    let roles = reference_roles
                        .iter()
                        .filter(|role| role_belongs_to_root(role, &field.name))
                        .collect::<Vec<_>>();
                    let had_roles = !roles.is_empty();
                    let mut collection_counts = reference_collection_counts(&roles);
                    for path in reference_collection_paths
                        .iter()
                        .filter(|path| role_path_belongs_to_root(path, &field.name))
                    {
                        collection_counts.entry(path.clone()).or_insert(0);
                    }
                    if let FieldType::Array { .. } = &field.ty {
                        let count = stored
                            .and_then(acacia_binary::Value::as_array)
                            .map_or(0, Vec::len);
                        fields.push(InspectorField {
                            group: group.to_string(),
                            name: name.to_string(),
                            value: count.to_string(),
                            raw_value: String::new(),
                            editable: true,
                            field_key: field.name.clone(),
                            component: component_name.clone(),
                            editor_kind: "array-header".to_string(),
                            enum_variants: Vec::new(),
                            option_values: Vec::new(),
                            is_script: false,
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
                            group: group.to_string(),
                            name: collection_path.clone(),
                            value: count.to_string(),
                            raw_value: String::new(),
                            editable: true,
                            field_key: collection_path.clone(),
                            component: component_name.clone(),
                            editor_kind: "array-header".to_string(),
                            enum_variants: Vec::new(),
                            option_values: Vec::new(),
                            is_script: false,
                            is_overridden: false,
                            revert_value: None,
                            array_index: -1,
                            fixed_size: false,
                            asset_type: None,
                            hints: FieldHints::of(field),
                        });
                    }
                    for role in roles {
                        let baseline_role = baseline_reference_roles
                            .iter()
                            .find(|baseline| baseline.path == role.path);
                        let current_value = reference_role_display(role, &node.refs);
                        let baseline_value = baseline_role.map(|baseline| {
                            reference_role_display(baseline, meta_refs(self, node))
                        });
                        let is_overridden = baseline_role.is_some_and(|baseline| {
                            baseline.target != role.target
                                || reference_entry_type(&node.refs, role.target)
                                    != reference_entry_type(
                                        self.expansion
                                            .get(&node.id)
                                            .map(|meta| &meta.source_baseline_refs)
                                            .unwrap_or(&node.refs),
                                        baseline.target,
                                    )
                        });
                        fields.push(InspectorField {
                            group: group.to_string(),
                            name: reference_role_label(role, &field.name, name),
                            value: current_value,
                            raw_value: String::new(),
                            editable: true,
                            field_key: role.path.clone(),
                            component: component_name.clone(),
                            editor_kind: "reference-type".to_string(),
                            enum_variants: reference_role_variants(role),
                            option_values: reference_role_option_values(role),
                            is_script: false,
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
                    if field.name == "filter"
                        && super::classification_fields::collider_component(component_name)
                    {
                        let presets = super::classification_fields::collision_presets(Path::new(
                            &self.project_path,
                        ));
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
                        fields.push(row);
                    }
                    append_table_fields(
                        &mut fields,
                        group,
                        component_name,
                        &field.name,
                        children,
                        stored,
                        Path::new(&self.project_path),
                    );
                    continue;
                }

                // An array of an inline-editable element type expands into one
                // header row (element count) plus one editable row per element,
                // so each element can be edited in place via `name[i]`. This is
                // gated to non-instance nodes because nested writes on node_asset
                // members are not supported yet (mirrors the write-path guard in
                // `set_node_component_field`). Arrays of non-editable elements
                // (nested arrays, tables, bytes, custom) and instance members
                // keep the single read-only summary row below.
                if let FieldType::Array { element } = &field.ty {
                    let (mut elem_kind, mut elem_variants, elem_editable) =
                        editor_kind_for_field(element);
                    if component_name == "acacia.core.Tags" || component_name == "Tags" {
                        elem_kind = "enum";
                        elem_variants = super::classification_fields::registered_tags(Path::new(
                            &self.project_path,
                        ));
                    }
                    if elem_editable
                        && !element.contains_reference()
                        && (!self.expansion.contains_key(&node.id)
                            || matches!(component_name.as_str(), "Tags" | "acacia.core.Tags"))
                    {
                        let elements = stored.and_then(acacia_binary::Value::as_array);
                        let count = elements.map(Vec::len).unwrap_or(0);
                        fields.push(InspectorField {
                            group: group.to_string(),
                            name: name.to_string(),
                            value: count.to_string(),
                            raw_value: String::new(),
                            editable: true,
                            field_key: field.name.clone(),
                            component: component_name.clone(),
                            editor_kind: "array-header".to_string(),
                            enum_variants: Vec::new(),
                            option_values: Vec::new(),
                            is_script: false,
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
                                    group: group.to_string(),
                                    name: format!("[{index}]"),
                                    value: format_component_value(element, item),
                                    raw_value: raw_number_value(element, item),
                                    editable: elem_editable,
                                    field_key: format!("{}[{index}]", field.name),
                                    component: component_name.clone(),
                                    editor_kind: elem_kind.to_string(),
                                    enum_variants: elem_variants.clone(),
                                    option_values: Vec::new(),
                                    is_script: false,
                                    is_overridden: false,
                                    revert_value: None,
                                    array_index: index as i32,
                                    // Variable-length component array: keep the
                                    // move/remove structure strip.
                                    fixed_size: false,
                                    asset_type: asset_type_for_field(element),
                                    hints: FieldHints::of(field),
                                });
                            }
                        }
                        continue;
                    }
                }

                // Override status: compare the effective value against the node_asset
                // baseline for this expanded node (only set for instance members).
                let (is_overridden, revert_value) = self
                    .expansion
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
                        .unwrap_or_else(|| {
                            format_component_field(
                                &field.ty,
                                baseline_stored,
                                field.default_value.as_ref(),
                            )
                        });
                        if baseline == value {
                            (false, None)
                        } else {
                            (true, Some(baseline))
                        }
                    })
                    .unwrap_or((false, None));
                fields.push(InspectorField {
                    group: group.to_string(),
                    name: name.to_string(),
                    value,
                    raw_value: raw_number_field(&field.ty, stored, field.default_value.as_ref()),
                    editable,
                    // The backend routes on the descriptor field NAME, not the
                    // display name shown in `name` above.
                    field_key: field.name.clone(),
                    component: component_name.clone(),
                    editor_kind: editor_kind.to_string(),
                    enum_variants,
                    option_values: reference_type_option_values(&field.ty),
                    is_script: false,
                    is_overridden,
                    revert_value,
                    array_index: -1,
                    fixed_size: false,
                    asset_type: asset_type_for_field(&field.ty),
                    hints: FieldHints::of(field),
                });
            }
            place_in_foldouts(&mut fields, &shown);
            if let Some(meta) = self.expansion.get(&node.id) {
                for row in &mut fields {
                    let root = if matches!(component_name.as_str(), "Tags" | "acacia.core.Tags") {
                        Some("names")
                    } else if super::classification_fields::collider_component(component_name)
                        && (row.field_key.starts_with("filter.")
                            || row.field_key == "__collision_preset")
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
                    } else if row.field_key.contains('.')
                        && !row.editor_kind.starts_with("reference")
                    {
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
}

fn role_belongs_to_root(role: &EditorReferenceRole, root: &str) -> bool {
    role_path_belongs_to_root(&role.path, root)
}

fn role_path_belongs_to_root(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with('.') || tail.starts_with('['))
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
        .then(|| {
            refs.get(rid)
                .map(acacia_node::SerializedReferenceEntry::type_id)
        })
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
        let Some((index, _)) = role
            .path
            .get(open + 1..)
            .and_then(|tail| tail.split_once(']'))
        else {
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

fn meta_refs<'a>(
    state: &'a EditorState,
    node: &'a Node,
) -> &'a acacia_node::SerializedReferenceTable {
    state
        .expansion
        .get(&node.id)
        .map(|meta| &meta.source_baseline_refs)
        .unwrap_or(&node.refs)
}

pub(super) fn append_table_fields(
    out: &mut Vec<InspectorField>,
    group: &str,
    component: &str,
    path: &str,
    fields: &[acacia_api_desc::FieldDescriptor],
    stored: Option<&acacia_binary::Value>,
    project: &Path,
) {
    for field in ordered(
        fields
            .iter()
            .filter(|field| field.visibility.editor_visible),
    ) {
        let key = format!("{path}.{}", field.name);
        let value = stored.and_then(|value| value.get(&field.name));
        if let FieldType::Table { fields } = &field.ty {
            append_table_fields(out, group, component, &key, fields, value, project);
            continue;
        }
        let (kind, mut variants, editable) = editor_kind_for_descriptor_field(field);
        if kind == "flags" {
            variants = resolve_layer_names(project, field);
        }
        let mut row = InspectorField::new(
            group,
            field_label(field),
            format_component_field(&field.ty, value, field.default_value.as_ref()),
        );
        row.raw_value = raw_number_field(&field.ty, value, field.default_value.as_ref());
        row.component = component.to_string();
        row.field_key = key;
        row.editor_kind = kind.to_string();
        row.enum_variants = variants;
        row.editable = editable;
        row.hints = FieldHints::of(field);
        row.asset_type = asset_type_for_field(&field.ty);
        out.push(row);
    }
}
