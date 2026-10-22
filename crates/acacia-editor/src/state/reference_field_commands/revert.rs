use super::*;

impl EditorState {
    pub(super) fn try_revert_instance_reference(
        &mut self,
        entity: &str,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
    ) -> Result<bool, EditorStateError> {
        let Some(segments) = parse_field_path(field) else {
            return Ok(false);
        };
        let Ok(root_type) = self.reference_root_type(owner, field, &segments) else {
            return Ok(false);
        };
        if !matches!(
            resolve_leaf_type(&root_type, &segments[1..]),
            Some(FieldType::Reference { .. })
        ) {
            return Ok(false);
        }
        let meta = self
            .expansion
            .get(entity)
            .cloned()
            .ok_or(EditorStateError::NoSelectedNode)?;
        let current = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == entity)
            .cloned()
            .ok_or_else(|| EditorStateError::InvalidNodeId(entity.to_string()))?;
        let mut baseline = current.clone();
        baseline.components = meta.source_baseline_components.clone();
        baseline.scripts = meta.source_baseline_scripts.clone();
        baseline.refs = meta.source_baseline_refs.clone();
        if let ReferenceFieldOwner::Script(script) = owner {
            let defaults = self
                .find_script_behavior(script)
                .map(super::super::component_tables::seed_script_table)
                .unwrap_or_default();
            baseline
                .scripts
                .entry(script.to_string())
                .or_insert_with(|| acacia_binary::Value::Table(defaults));
        }
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .cloned()
            .ok_or_else(|| owner.invalid(field, "", "field-map owner layout is unavailable"))?;
        let schema = self
            .reference_schema
            .clone()
            .ok_or_else(|| owner.invalid(field, "", "field-map reference schema is unavailable"))?;
        let current_payload = encode_owner_payload(&layout, owner_table(&current, owner)?)
            .map_err(|message| owner.invalid(field, "", message))?;
        let baseline_payload = encode_owner_payload(&layout, owner_table(&baseline, owner)?)
            .map_err(|message| owner.invalid(field, "", message))?;
        let current_roles = schema
            .owner_payload_reference_roles(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &current_payload,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        let baseline_roles = schema
            .owner_payload_reference_roles(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &baseline_payload,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        let current_role = current_roles
            .iter()
            .find(|role| reference_role_path(role) == field)
            .ok_or_else(|| owner.invalid(field, "", "current payload has no reference role"))?;
        let baseline_role = baseline_roles
            .iter()
            .find(|role| reference_role_path(role) == field)
            .ok_or_else(|| owner.invalid(field, "", "baseline payload has no reference role"))?;
        let replacement = if baseline_role.target().is_null() {
            ReferenceRoleReplacement::Null
        } else {
            let target = baseline_role.target().get();
            let concrete_type_id = baseline
                .refs
                .get(target)
                .map(SerializedReferenceEntry::type_id)
                .ok_or_else(|| {
                    owner.invalid(
                        field,
                        "",
                        format!("baseline reference role targets missing RID {target}"),
                    )
                })?;
            ReferenceRoleReplacement::Reference {
                id: baseline_role.target(),
                concrete_type_id,
            }
        };
        let mut next = current;
        let mapping = self
            .restore_instance_reference_roots(
                &mut next,
                &baseline.refs,
                &[baseline_role.target().get()],
            )
            .map_err(|message| owner.invalid(field, "", message))?;
        let current_payload = encode_owner_payload(&layout, owner_table(&next, owner)?)
            .map_err(|message| owner.invalid(field, "", message))?;
        let slot = super::revert_refs::remapped_role_slot(
            &schema,
            owner_type_id,
            &current_payload,
            current_role,
            &mapping,
        )
        .map_err(|message| owner.invalid(field, "", message))?;
        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &current_payload,
                &slot,
                replacement,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        apply_replaced_role_to_table(
            &layout,
            &slot,
            &replaced,
            owner_table_mut(&mut next, owner)?,
            &segments,
            &root_type,
        )
        .map_err(|message| owner.invalid(field, "", message))?;
        restore_missing_baseline_refs(&mut next.refs, &meta.source_baseline_refs)
            .map_err(|message| owner.invalid(field, "", message))?;
        self.sweep_unreachable_references(&mut next)
            .map_err(|message| owner.invalid(field, "", message))?;
        next.refresh_inspector_fields();
        self.commit_instance_reference_edit(owner, field, next, &meta, &segments, "Revert")?;
        Ok(true)
    }
}
