use super::component_tables::seed_script_table;
use super::field_path::{FieldPathSeg, field_path_value, parse_field_path, set_field_path_value};
use super::field_values::invalid_script_field;
use super::reference_field_commands::{restore_missing_baseline_refs, role_path_belongs_to_root};
use super::script_field_defaults::{rename_former_script_keys, script_field_value};
use super::{EditorState, EditorStateError};

impl EditorState {
    pub(super) fn try_revert_instance_script_field(
        &mut self,
        entity: &str,
        script: &str,
        field: &str,
    ) -> Result<bool, EditorStateError> {
        let Some(meta) = self.expansion.get(entity).cloned() else {
            return Ok(false);
        };
        let node = self.script_edit_node(entity)?;
        if !node.scripts.contains_key(script) {
            return Ok(false);
        }
        let segments = parse_field_path(field)
            .ok_or_else(|| invalid_script_field(script, field, "", "malformed field path"))?;
        let defaults = self
            .find_script_behavior(script)
            .map(seed_script_table)
            .unwrap_or_default();
        let mut baseline = meta
            .source_baseline_scripts
            .get(script)
            .and_then(acacia_binary::Value::as_table)
            .cloned()
            .unwrap_or(defaults);
        if let Some(behavior) = self.find_script_behavior(script) {
            rename_former_script_keys(&mut baseline, &behavior.descriptor.fields);
            for field in &behavior.descriptor.fields {
                let value = script_field_value(field, baseline.get(&field.name));
                baseline.insert(field.name.clone(), value);
            }
        }
        let source = field_path_value(&baseline, &segments).cloned();
        let missing_element = source.is_none()
            && segments
                .iter()
                .any(|segment| matches!(segment, FieldPathSeg::Index(_)));
        if !missing_element && self.try_revert_instance_script_reference(entity, script, field)? {
            return Ok(true);
        }
        let mut next = node.clone();
        if self
            .script_field_type(script, field)
            .is_ok_and(|ty| ty.contains_reference())
        {
            let mut source_node = node.clone();
            source_node.scripts = meta.source_baseline_scripts.clone();
            source_node.scripts.insert(
                script.to_string(),
                acacia_binary::Value::Table(baseline.clone()),
            );
            source_node.refs = meta.source_baseline_refs.clone();
            let FieldPathSeg::Key(root) = &segments[0] else {
                return Err(invalid_script_field(
                    script,
                    field,
                    "",
                    "field path must start with a field name",
                ));
            };
            let path = if source.is_some() { field } else { root };
            let roots: Vec<u64> = self
                .script_reference_roles(&source_node, script)?
                .iter()
                .filter(|role| role_path_belongs_to_root(&role.path, path))
                .map(|role| role.target)
                .collect();
            self.restore_instance_reference_roots(&mut next, &meta.source_baseline_refs, &roots)
                .map_err(|message| invalid_script_field(script, field, "", message))?;
        }
        let table = next
            .scripts
            .get_mut(script)
            .and_then(acacia_binary::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            })?;
        if let Some(source) = source {
            set_field_path_value(table, &segments, source)
                .map_err(|message| invalid_script_field(script, field, "", message))?;
        } else {
            let FieldPathSeg::Key(root) = &segments[0] else {
                return Err(invalid_script_field(
                    script,
                    field,
                    "",
                    "field path must start with a field name",
                ));
            };
            match baseline.get(root) {
                Some(source) => {
                    table.insert(root.clone(), source.clone());
                }
                None => {
                    table.remove(root);
                }
            }
        }
        restore_missing_baseline_refs(&mut next.refs, &meta.source_baseline_refs)
            .map_err(|message| invalid_script_field(script, field, "", message))?;
        self.sweep_unreachable_references(&mut next)
            .map_err(|message| invalid_script_field(script, field, "", message))?;
        self.commit_script_field_edit(&node, next, script, field, "Revert")?;
        Ok(true)
    }
}
