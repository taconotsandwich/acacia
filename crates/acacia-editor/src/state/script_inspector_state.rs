use std::borrow::Cow;

use super::component_inspector_state::DescriptorFieldRender;
use super::component_tables::seed_script_table;
use super::field_display::scalar_value_string;
use super::field_path::field_path_value;
use super::inspector::InspectorField;
use super::inspector_rows::{raw_script_field_rows, script_header_row, script_notice_row};
use super::reference_field_commands::DescriptorOwnerKind;
use super::script_field_defaults::{script_field_value, stored_script_field};
use super::{EditorState, Node, ScriptBehaviorEntry, editor_kind_for_field, ordered};
use acacia_editor_protocol::field_path::parse_field_path;

impl EditorState {
    /// Resolve the behaviour-manifest entry for an attached script key. Node
    /// files store script keys as the generated full runtime/world name.
    pub(crate) fn find_script_behavior(&self, script_key: &str) -> Option<&ScriptBehaviorEntry> {
        self.script_behaviors
            .iter()
            .find(|behavior| behavior.is_named(script_key))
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
                fields.push(script_header_row(script_name, scalar_value_string(script_value)));
                continue;
            };

            fields.push(script_header_row(script_name, script_name.clone()));

            match self.find_script_behavior(script_name) {
                Some(behavior) => {
                    fields.extend(self.descriptor_script_field_rows(node, script_name, behavior, table));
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
        let table = baseline.scripts.get(script).and_then(acacia_binary::Value::as_table);
        let Some(table) = table else {
            return;
        };
        let original = match behavior {
            Some(behavior) => self.descriptor_script_field_rows(&baseline, script, behavior, table),
            None => raw_script_field_rows(script, table),
        };
        let current = node.scripts.get(script).and_then(acacia_binary::Value::as_table);
        for row in rows.iter_mut().filter(|row| !row.field_key.is_empty()) {
            let source_row = original.iter().find(|source| source.field_key == row.field_key);
            let stored = parse_field_path(&row.field_key)
                .and_then(|path| Some((field_path_value(current?, &path)?, field_path_value(table, &path)?)));
            row.is_overridden |= stored.map_or_else(
                || source_row.is_none_or(|source| row.value != source.value || row.raw_value != source.raw_value),
                |(current, source)| current != source,
            );
            row.revert_value = row
                .is_overridden
                .then(|| source_row.map(|source| source.value.clone()).unwrap_or_default());
        }
    }

    /// Typed rows for a script whose behaviour entry was found. One row per
    /// editor-visible descriptor field; the value comes from the script table,
    /// falling back to the descriptor default when the key is absent.
    fn descriptor_script_field_rows(
        &self,
        node: &Node,
        script_name: &str,
        behavior: &ScriptBehaviorEntry,
        table: &acacia_binary::Table,
    ) -> Vec<InspectorField> {
        let reference_roles = self.script_reference_roles(node, script_name).unwrap_or_default();
        let reference_collection_paths = self.script_reference_collection_paths(script_name).unwrap_or_default();
        let baseline_reference_roles =
            self.baseline_owner_reference_roles(node, DescriptorOwnerKind::Script, script_name);
        let shown = ordered(behavior.editor_visible_fields());
        self.build_descriptor_inspector_fields(
            DescriptorFieldRender {
                owner_kind: DescriptorOwnerKind::Script,
                owner_name: script_name,
                group: script_name,
                node,
                shown: &shown,
                reference_roles: &reference_roles,
                reference_collection_paths: &reference_collection_paths,
                baseline_reference_roles: &baseline_reference_roles,
                expand_arrays: true,
            },
            |field| Some(Cow::Owned(script_field_value(field, stored_script_field(table, field)))),
            editor_kind_for_field,
            |_, _, _| {},
            |_, _| (false, None),
        )
    }
}
