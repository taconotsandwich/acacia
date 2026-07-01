use std::path::Path;

use acacia_api_desc::FieldType;

use super::field_display::{format_component_field, format_component_toml, scalar_toml_string};
use super::inspector::InspectorField;
use super::inspector_rows::{raw_script_field_rows, script_header_row, script_notice_row};
use super::{
    asset_type_for_field, editor_kind_for_descriptor_field, editor_kind_for_field,
    flags_attribute_names, resolve_layer_names, EditorState, Node, ScriptBehaviorEntry,
};

impl EditorState {
    /// Resolve the behaviour-manifest entry for an attached script key. Node
    /// files store script keys as the generated full runtime/world name.
    pub(super) fn find_script_behavior(&self, script_key: &str) -> Option<&ScriptBehaviorEntry> {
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
            // Defensive: a non-table script value should not occur, but keep it
            // visible as a read-only row rather than dropping it.
            let Some(table) = script_value.as_table() else {
                fields.push(script_header_row(
                    script_name,
                    scalar_toml_string(script_value),
                ));
                continue;
            };

            fields.push(script_header_row(script_name, script_name.clone()));

            match self.find_script_behavior(script_name) {
                Some(behavior) => {
                    fields.extend(self.descriptor_script_field_rows(
                        &node.id,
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
        }
        fields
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
        node_id: &str,
        script_name: &str,
        behavior: &ScriptBehaviorEntry,
        table: &toml::Table,
    ) -> Vec<InspectorField> {
        let mut rows = Vec::new();
        for field in behavior.editor_visible_fields() {
            let stored = table.get(&field.name);
            let value = format_component_field(&field.ty, stored, field.default_value.as_ref());
            let name = if field.display_name.is_empty() {
                field.name.as_str()
            } else {
                field.display_name.as_str()
            };
            let (editor_kind, mut enum_variants, editable) =
                editor_kind_for_descriptor_field(field);
            // A C# `[Flags]` script field shares the layer-mask checklist: its
            // resolved layer names (authored slots first, attribute names next,
            // `Layer N` fallback) go in `enum_variants` like a component mask.
            if editor_kind == "flags" {
                enum_variants = resolve_layer_names(
                    Path::new(&self.project_path),
                    &flags_attribute_names(field).unwrap_or_default(),
                );
            }

            // An array of an inline-editable element type expands into one
            // header row (element count) plus one editable row per element, so
            // each element edits in place via `name[i]` through the same
            // path-traversing script write path. Gated to non-instance nodes
            // because script edits on node_asset members are not supported (the
            // write path operates on the authored node, mirroring
            // `set_node_script_field`). Arrays of non-editable element types
            // (nested arrays, tables, bytes, custom) and instance members keep
            // the single read-only summary row below.
            if let FieldType::Array { element } = &field.ty {
                let (elem_kind, elem_variants, elem_editable) = editor_kind_for_field(element);
                if elem_editable && !self.expansion.contains_key(node_id) {
                    let elements = stored.and_then(toml::Value::as_array);
                    let count = elements.map(Vec::len).unwrap_or(0);
                    rows.push(InspectorField {
                        group: script_name.to_string(),
                        name: name.to_string(),
                        value: count.to_string(),
                        editable: true,
                        field_key: field.name.clone(),
                        component: script_name.to_string(),
                        editor_kind: "array-header".to_string(),
                        enum_variants: Vec::new(),
                        is_script: true,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type: None,
                    });
                    if let Some(items) = elements {
                        for (index, item) in items.iter().enumerate() {
                            rows.push(InspectorField {
                                group: script_name.to_string(),
                                name: format!("[{index}]"),
                                value: format_component_toml(element, item),
                                editable: elem_editable,
                                field_key: format!("{}[{index}]", field.name),
                                component: script_name.to_string(),
                                editor_kind: elem_kind.to_string(),
                                enum_variants: elem_variants.clone(),
                                is_script: true,
                                is_overridden: false,
                                revert_value: None,
                                array_index: index as i32,
                                // Variable-length script array: keep the
                                // move/remove structure strip.
                                fixed_size: false,
                                asset_type: asset_type_for_field(element),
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
                editable,
                // The write path routes on the descriptor field NAME, not the
                // display name shown above.
                field_key: field.name.clone(),
                component: script_name.to_string(),
                editor_kind: editor_kind.to_string(),
                enum_variants,
                is_script: true,
                is_overridden: false,
                revert_value: None,
                array_index: -1,
                fixed_size: false,
                asset_type: asset_type_for_field(&field.ty),
            });
        }
        rows
    }
}
