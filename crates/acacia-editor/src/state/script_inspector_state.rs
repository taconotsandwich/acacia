use std::collections::BTreeMap;
use std::path::Path;

use acacia_api_desc::FieldType;

use super::FieldHints;
use super::component_inspector_state::append_table_fields;
use super::component_tables::seed_script_table;
use super::field_display::{
    format_component_field, format_component_value, raw_number_field, raw_number_value,
    scalar_value_string,
};
use super::field_path::{field_path_value, parse_field_path};
use super::inspector::InspectorField;
use super::inspector_rows::{raw_script_field_rows, script_header_row, script_notice_row};
use super::reference_field_commands::{
    EditorReferenceRole, reference_role_display, reference_role_option_values,
    reference_role_variants,
};
use super::script_field_defaults::{script_field_value, stored_script_field};
use super::{
    EditorState, Node, ScriptBehaviorEntry, asset_type_for_field, editor_kind_for_descriptor_field,
    editor_kind_for_field, field_label, ordered, place_in_foldouts, reference_picker_display,
    reference_type_option_values, resolve_layer_names,
};

impl EditorState {
    /// Resolve the behaviour-manifest entry for an attached script key. Node
    /// files store script keys as the generated full runtime/world name.
    pub(crate) fn find_script_behavior(&self, script_key: &str) -> Option<&ScriptBehaviorEntry> {
        self.script_behaviors
            .iter()
            .find(|behavior| behavior.full_name == script_key)
    }

    /// Build typed inspector rows for the node's attached C# scripts. Each script
    /// renders as a labeled group (the script key) headed by a non-editable Script
    /// row, then one editable row per serialized field.
    ///
    /// When the script resolves to a behaviour-manifest entry, its rows are driven
    /// by the manifest's typed [`FieldDescriptor`]s — the same model and widgets as
    /// component and data-asset fields — so the value comes from the node's script
    /// table, falling back to the descriptor default when the key is absent. When
    /// the script has no manifest entry (an attached script the last Build Scripts
    /// did not produce, e.g. a renamed or not-yet-built script), the section shows
    /// a clear non-blocking notice and falls back to rendering whatever raw values
    /// the table already holds, so a hand-authored table stays visible.
    pub(super) fn script_inspector_fields(&self, node: &Node) -> Vec<InspectorField> {
        let mut fields = Vec::new();
        for (script_name, script_value) in &node.scripts {
            let first = fields.len();
            // Defensive: a non-table script value should not occur, but keep it
            // visible as a read-only row rather than dropping it.
            let Some(table) = script_value.as_table() else {
                fields.push(script_header_row(
                    script_name,
                    scalar_value_string(script_value),
                ));
                continue;
            };

            fields.push(script_header_row(script_name, script_name.clone()));

            match self.find_script_behavior(script_name) {
                Some(behavior) => {
                    fields.extend(self.descriptor_script_field_rows(
                        node,
                        script_name,
                        behavior,
                        table,
                    ));
                }
                None => {
                    // No manifest entry — surface a non-blocking notice so the
                    // user knows fields cannot be schema-driven until a build, then
                    // fall back to the raw stored values.
                    fields.push(script_notice_row(
                        script_name,
                        "Script not in manifest — run Build Scripts to edit its fields.",
                    ));
                    fields.extend(raw_script_field_rows(script_name, table));
                }
            }
            self.mark_script_overrides(node, script_name, &mut fields[first..]);
        }
        fields
    }

    fn mark_script_overrides(&self, node: &Node, script: &str, rows: &mut [InspectorField]) {
        let Some(meta) = self.expansion.get(&node.id) else {
            return;
        };
        let mut baseline = node.clone();
        baseline.components = meta.source_baseline_components.clone();
        baseline.scripts = meta.source_baseline_scripts.clone();
        baseline.refs = meta.source_baseline_refs.clone();
        let behavior = self.find_script_behavior(script);
        let defaults = behavior.map(seed_script_table).unwrap_or_default();
        baseline
            .scripts
            .entry(script.to_string())
            .or_insert_with(|| acacia_binary::Value::Table(defaults));
        let table = baseline
            .scripts
            .get(script)
            .and_then(acacia_binary::Value::as_table);
        let Some(table) = table else {
            return;
        };
        let original = match behavior {
            Some(behavior) => self.descriptor_script_field_rows(&baseline, script, behavior, table),
            None => raw_script_field_rows(script, table),
        };
        let current = node
            .scripts
            .get(script)
            .and_then(acacia_binary::Value::as_table);
        for row in rows.iter_mut().filter(|row| !row.field_key.is_empty()) {
            let source_row = original
                .iter()
                .find(|source| source.field_key == row.field_key);
            let stored = parse_field_path(&row.field_key).and_then(|path| {
                Some((
                    field_path_value(current?, &path)?,
                    field_path_value(table, &path)?,
                ))
            });
            row.is_overridden |= stored.map_or_else(
                || {
                    source_row.is_none_or(|source| {
                        row.value != source.value || row.raw_value != source.raw_value
                    })
                },
                |(current, source)| current != source,
            );
            row.revert_value = row.is_overridden.then(|| {
                source_row
                    .map(|source| source.value.clone())
                    .unwrap_or_default()
            });
        }
    }

    /// Typed rows for a script whose behaviour entry was found. One row per
    /// editor-visible descriptor field; the value comes from the script table,
    /// falling back to the descriptor default when the key is absent. An array
    /// field of an inline-editable element type expands into an `array-header`
    /// row plus one editable element row per stored value, exactly like a
    /// component array — both render through the shared widgets and the element
    /// rows address values via the `name[i]` path the script write path traverses.
    fn descriptor_script_field_rows(
        &self,
        node: &Node,
        script_name: &str,
        behavior: &ScriptBehaviorEntry,
        table: &acacia_binary::Table,
    ) -> Vec<InspectorField> {
        let mut rows = Vec::new();
        let reference_roles = self
            .script_reference_roles(node, script_name)
            .unwrap_or_default();
        let reference_collection_paths = self
            .script_reference_collection_paths(script_name)
            .unwrap_or_default();
        let baseline_reference_roles = self
            .expansion
            .get(&node.id)
            .map(|meta| {
                let mut baseline = node.clone();
                baseline.scripts = meta.source_baseline_scripts.clone();
                baseline.refs = meta.source_baseline_refs.clone();
                self.script_reference_roles(&baseline, script_name)
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let shown = ordered(behavior.editor_visible_fields());
        for field in shown.iter().copied() {
            let effective = script_field_value(field, stored_script_field(table, field));
            let stored = Some(&effective);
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
            // A C# `[Flags]` script field shares the layer-mask checklist: its
            // resolved layer names (authored slots first, attribute names next,
            // `Layer N` fallback) go in `enum_variants` like a component mask.
            if editor_kind == "flags" {
                enum_variants = resolve_layer_names(Path::new(&self.project_path), field);
            }

            if field.ty.contains_reference() {
                let roles = reference_roles
                    .iter()
                    .filter(|role| script_role_belongs_to_root(role, &field.name))
                    .collect::<Vec<_>>();
                let had_roles = !roles.is_empty();
                let mut collection_counts = reference_collection_counts(&roles);
                for path in reference_collection_paths
                    .iter()
                    .filter(|path| script_role_path_belongs_to_root(path, &field.name))
                {
                    collection_counts.entry(path.clone()).or_insert(0);
                }
                if let FieldType::Array { .. } = &field.ty {
                    let count = stored
                        .and_then(acacia_binary::Value::as_array)
                        .map_or(0, Vec::len);
                    rows.push(InspectorField {
                        group: script_name.to_string(),
                        name: name.to_string(),
                        value: count.to_string(),
                        raw_value: String::new(),
                        editable: true,
                        field_key: field.name.clone(),
                        component: script_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        option_values: Vec::new(),
                        is_script: true,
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
                    rows.push(InspectorField {
                        group: script_name.to_string(),
                        name: collection_path.clone(),
                        value: count.to_string(),
                        raw_value: String::new(),
                        editable: true,
                        field_key: collection_path.clone(),
                        component: script_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        option_values: Vec::new(),
                        is_script: true,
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
                    let baseline_refs = self
                        .expansion
                        .get(&node.id)
                        .map(|meta| &meta.source_baseline_refs)
                        .unwrap_or(&node.refs);
                    let is_overridden = baseline_role.is_some_and(|baseline| {
                        baseline.target != role.target
                            || script_reference_entry_type(&node.refs, role.target)
                                != script_reference_entry_type(baseline_refs, baseline.target)
                    });
                    rows.push(InspectorField {
                        group: script_name.to_string(),
                        name: script_reference_role_label(role, &field.name, name),
                        value: reference_role_display(role, &node.refs),
                        raw_value: String::new(),
                        editable: true,
                        field_key: role.path.clone(),
                        component: script_name.to_string(),
                        editor_kind: "reference-type".to_string(),
                        enum_variants: reference_role_variants(role),
                        option_values: reference_role_option_values(role),
                        is_script: true,
                        is_overridden,
                        revert_value: baseline_role
                            .map(|baseline| reference_role_display(baseline, baseline_refs)),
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

            if let FieldType::Table { fields } = &field.ty {
                let first = rows.len();
                append_table_fields(
                    &mut rows,
                    script_name,
                    script_name,
                    &field.name,
                    fields,
                    stored,
                    Path::new(&self.project_path),
                );
                for row in &mut rows[first..] {
                    row.is_script = true;
                }
                continue;
            }

            if let FieldType::Array { element } = &field.ty {
                let (elem_kind, elem_variants, elem_editable) = editor_kind_for_field(element);
                if elem_editable && !element.contains_reference() {
                    let elements = stored.and_then(acacia_binary::Value::as_array);
                    let count = elements.map(Vec::len).unwrap_or(0);
                    rows.push(InspectorField {
                        group: script_name.to_string(),
                        name: name.to_string(),
                        value: count.to_string(),
                        raw_value: String::new(),
                        editable: true,
                        field_key: field.name.clone(),
                        component: script_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        option_values: Vec::new(),
                        is_script: true,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type: None,
                        hints: FieldHints::of(field),
                    });
                    if let Some(items) = elements {
                        for (index, item) in items.iter().enumerate() {
                            rows.push(InspectorField {
                                group: script_name.to_string(),
                                name: format!("[{index}]"),
                                value: format_component_value(element, item),
                                raw_value: raw_number_value(element, item),
                                editable: elem_editable,
                                field_key: format!("{}[{index}]", field.name),
                                component: script_name.to_string(),
                                editor_kind: elem_kind.to_string(),
                                enum_variants: elem_variants.clone(),
                                option_values: Vec::new(),
                                is_script: true,
                                is_overridden: false,
                                revert_value: None,
                                array_index: index as i32,
                                // Variable-length script array: keep the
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

            rows.push(InspectorField {
                group: script_name.to_string(),
                name: name.to_string(),
                value,
                raw_value: raw_number_field(&field.ty, stored, field.default_value.as_ref()),
                editable,
                // The write path routes on the descriptor field NAME, not the
                // display name shown above.
                field_key: field.name.clone(),
                component: script_name.to_string(),
                editor_kind: editor_kind.to_string(),
                enum_variants,
                option_values: reference_type_option_values(&field.ty),
                is_script: true,
                is_overridden: false,
                revert_value: None,
                array_index: -1,
                fixed_size: false,
                asset_type: asset_type_for_field(&field.ty),
                hints: FieldHints::of(field),
            });
        }
        place_in_foldouts(&mut rows, &shown);
        rows
    }
}

fn script_role_belongs_to_root(role: &EditorReferenceRole, root: &str) -> bool {
    script_role_path_belongs_to_root(&role.path, root)
}

fn script_role_path_belongs_to_root(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with('.') || tail.starts_with('['))
}

fn script_reference_role_label(role: &EditorReferenceRole, root: &str, root_label: &str) -> String {
    if role.path == root {
        root_label.to_string()
    } else {
        role.path.clone()
    }
}

fn script_reference_entry_type(
    refs: &acacia_node::SerializedReferenceTable,
    rid: u64,
) -> Option<u64> {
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
