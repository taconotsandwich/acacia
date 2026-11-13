use super::*;

impl EditorState {
    pub(super) fn set_node_reference_type(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        type_id: Option<u64>,
    ) -> Result<(), EditorStateError> {
        let selected_value = type_id.unwrap_or(0).to_string();
        let segments = parse_field_path(field).ok_or_else(|| {
            owner.invalid(
                field,
                &selected_value,
                "malformed serialized-reference field path",
            )
        })?;
        let descriptor_root_type = self.reference_root_type(owner, field, &segments)?;
        let descriptor_contract = match resolve_leaf_type(&descriptor_root_type, &segments[1..]) {
            Some(FieldType::Reference { contract }) => contract,
            _ => {
                return Err(owner.invalid(
                    field,
                    "",
                    "field path does not resolve to a serialized-reference role",
                ));
            }
        };
        let meta = self.expansion.get(node_id).cloned();
        let mut current_node = if meta.is_some() {
            self.expanded_nodes
                .iter()
                .find(|node| node.id == node_id)
                .cloned()
        } else {
            self.nodes.iter().find(|node| node.id == node_id).cloned()
        }
        .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        self.rename_former_owner_keys(&mut current_node, owner);
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .cloned()
            .ok_or_else(|| {
                owner.invalid(
                    field,
                    &selected_value,
                    format!(
                        "field-map metadata has no serialized owner layout for type ID {owner_type_id}"
                    ),
                )
            })?;
        let schema = self.reference_schema.clone().ok_or_else(|| {
            owner.invalid(
                field,
                &selected_value,
                "field-map metadata has no serialized-reference schema",
            )
        })?;
        let current_table = owner_table(&current_node, owner)?;
        let payload = encode_owner_payload(&layout, current_table).map_err(|message| {
            owner.invalid(
                field,
                &selected_value,
                format!("invalid owner payload: {message}"),
            )
        })?;
        let roles = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, owner_type_id, &payload)
            .map_err(|error| owner.invalid(field, &selected_value, error.to_string()))?;
        let role = roles
            .iter()
            .find(|role| reference_role_path(role) == field)
            .ok_or_else(|| {
                owner.invalid(
                    field,
                    &selected_value,
                    "field-map metadata has no serialized-reference role at this path",
                )
            })?;
        validate_descriptor_contract(descriptor_contract, role.contract(), &schema)
            .map_err(|message| owner.invalid(field, &selected_value, message))?;
        if let Some(type_id) = type_id
            && type_id != 0
            && !role.contract().accepts(type_id)
        {
            return Err(owner.invalid(
                field,
                &selected_value,
                format!(
                    "serialized-reference type ID {type_id} is not an implementer of {}",
                    role.contract().declared_type()
                ),
            ));
        }

        let current_rid = role.target().get();
        let same_selection = if let Some(type_id) = type_id {
            if type_id == 0 {
                return Err(owner.invalid(
                    field,
                    &selected_value,
                    "concrete serialized-reference type ID zero is invalid; select null explicitly",
                ));
            }
            current_rid != 0
                && current_node
                    .refs
                    .get(current_rid)
                    .is_some_and(|entry| entry.type_id() == type_id)
        } else {
            current_rid == 0
        };
        if same_selection {
            let mut swept = current_node.clone();
            self.sweep_unreachable_references(&mut swept)
                .map_err(|message| owner.invalid(field, &selected_value, message))?;
            if swept.refs == current_node.refs {
                return Ok(());
            }
            swept.refresh_inspector_fields();
            return match meta {
                None => self.commit_plain_reference_edit(node_id, owner, field, swept),
                Some(meta) => self
                    .commit_instance_reference_edit(owner, field, swept, &meta, &segments, "Clean"),
            };
        }

        let mut next_node = current_node.clone();
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| owner.invalid(field, &selected_value, message))?;
        let replacement = match type_id {
            None => ReferenceRoleReplacement::Null,
            Some(type_id) => {
                let defaults = self.reference_type_defaults.get(&type_id).ok_or_else(|| {
                    owner.invalid(
                        field,
                        &selected_value,
                        format!(
                            "field-map metadata has no authoritative defaults for serialized-reference type ID {type_id}"
                        ),
                    )
                })?;
                let expected_name = schema.reference_type_name(type_id).ok_or_else(|| {
                    owner.invalid(
                        field,
                        &selected_value,
                        format!("field-map metadata has no concrete reference type {type_id}"),
                    )
                })?;
                if defaults.full_name != expected_name {
                    return Err(owner.invalid(
                        field,
                        &selected_value,
                        format!(
                            "field-map metadata type ID {type_id} names {}, but the reference schema names {expected_name}",
                            defaults.full_name
                        ),
                    ));
                }
                let reserved = meta.as_ref().map(|meta| &meta.source_baseline_refs);
                let rid = lowest_unused_rid(&next_node.refs, reserved)
                    .map_err(|message| owner.invalid(field, &selected_value, message))?;
                let entry = SerializedReferenceEntry::new(
                    type_id,
                    defaults.fixed.clone(),
                    defaults.dynamic.clone(),
                )
                .map_err(|message| owner.invalid(field, &selected_value, message))?;
                next_node
                    .refs
                    .insert(rid, entry)
                    .map_err(|message| owner.invalid(field, &selected_value, message))?;
                ReferenceRoleReplacement::Reference {
                    id: ReferenceId::new(rid).map_err(|error| {
                        owner.invalid(field, &selected_value, error.to_string())
                    })?,
                    concrete_type_id: type_id,
                }
            }
        };
        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &payload,
                role.slot(),
                replacement,
            )
            .map_err(|error| owner.invalid(field, &selected_value, error.to_string()))?;
        let next_table = owner_table_mut(&mut next_node, owner)?;
        if let ReferenceFieldOwner::Script(script) = owner {
            let behavior = self
                .find_script_behavior(script)
                .expect("the reference type resolved its script");
            materialize_script_path(next_table, &behavior.descriptor.fields, &segments)
                .map_err(|message| owner.invalid(field, &selected_value, message))?;
        }
        apply_replaced_role_to_table(
            &layout,
            role.slot(),
            &replaced,
            next_table,
            &segments,
            &descriptor_root_type,
        )
        .map_err(|message| owner.invalid(field, &selected_value, message))?;
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| owner.invalid(field, &selected_value, message))?;
        next_node.refresh_inspector_fields();

        match meta {
            None => self.commit_plain_reference_edit(node_id, owner, field, next_node),
            Some(meta) => self.commit_instance_reference_edit(
                owner, field, next_node, &meta, &segments, "Override",
            ),
        }
    }
}
