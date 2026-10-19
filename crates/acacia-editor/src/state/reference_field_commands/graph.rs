use super::*;

impl EditorState {
    pub(in crate::state) fn try_revert_instance_component_reference(
        &mut self,
        entity: &str,
        component: &str,
        field: &str,
    ) -> Result<bool, EditorStateError> {
        let Some(segments) = parse_field_path(field) else {
            return Ok(false);
        };
        let owner = ReferenceFieldOwner::Component(component);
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
        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &current_payload,
                current_role.slot(),
                replacement,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        let mut next = current;
        apply_replaced_role_to_table(
            &layout,
            current_role.slot(),
            &replaced,
            owner_table_mut(&mut next, owner)?,
            &segments,
            &root_type,
        )
        .map_err(|message| owner.invalid(field, "", message))?;
        self.sweep_unreachable_references(&mut next)
            .map_err(|message| owner.invalid(field, "", message))?;
        next.refresh_inspector_fields();
        self.commit_instance_reference_edit(owner, field, next, &meta, &segments, "Revert")?;
        Ok(true)
    }

    pub(in crate::state) fn component_reference_roles(
        &self,
        node: &crate::state::Node,
        component: &str,
    ) -> Result<Vec<EditorReferenceRole>, EditorStateError> {
        self.owner_reference_roles(node, ReferenceFieldOwner::Component(component))
    }

    pub(in crate::state) fn script_reference_roles(
        &self,
        node: &crate::state::Node,
        script: &str,
    ) -> Result<Vec<EditorReferenceRole>, EditorStateError> {
        self.owner_reference_roles(node, ReferenceFieldOwner::Script(script))
    }

    pub(in crate::state) fn component_reference_collection_paths(
        &self,
        component: &str,
    ) -> Result<Vec<String>, EditorStateError> {
        self.owner_reference_collection_paths(ReferenceFieldOwner::Component(component))
    }

    pub(in crate::state) fn script_reference_collection_paths(
        &self,
        script: &str,
    ) -> Result<Vec<String>, EditorStateError> {
        self.owner_reference_collection_paths(ReferenceFieldOwner::Script(script))
    }

    fn owner_reference_collection_paths(
        &self,
        owner: ReferenceFieldOwner<'_>,
    ) -> Result<Vec<String>, EditorStateError> {
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .ok_or_else(|| owner.invalid("", "", "field-map owner layout is unavailable"))?;
        Ok(layout
            .dynamic_fields
            .iter()
            .filter(|field| {
                field.kind != acacia_scripting_core::field_map::DynamicFieldKind::Scalar
                    && field.contains_reference_rid()
            })
            .map(|field| field.name.clone())
            .collect())
    }

    fn owner_reference_roles(
        &self,
        node: &crate::state::Node,
        owner: ReferenceFieldOwner<'_>,
    ) -> Result<Vec<EditorReferenceRole>, EditorStateError> {
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .ok_or_else(|| owner.invalid("", "", "field-map owner layout is unavailable"))?;
        let schema = self
            .reference_schema
            .as_ref()
            .ok_or_else(|| owner.invalid("", "", "field-map reference schema is unavailable"))?;
        let payload = encode_owner_payload(layout, owner_table(node, owner)?)
            .map_err(|message| owner.invalid("", "", message))?;
        schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, owner_type_id, &payload)
            .map_err(|error| owner.invalid("", "", error.to_string()))
            .map(|roles| {
                roles
                    .into_iter()
                    .map(|role| {
                        let mut implementers = role
                            .contract()
                            .implementations()
                            .map(|implementation| {
                                let type_id = implementation.concrete_type_id();
                                acacia_api_desc::ReferenceImplementer {
                                    full_name: schema
                                        .reference_type_name(type_id)
                                        .unwrap_or("<unknown reference type>")
                                        .to_string(),
                                    type_id,
                                }
                            })
                            .collect::<Vec<_>>();
                        implementers.sort_by(|left, right| {
                            left.full_name
                                .cmp(&right.full_name)
                                .then_with(|| left.type_id.cmp(&right.type_id))
                        });
                        EditorReferenceRole {
                            path: reference_role_path(&role),
                            target: role.target().get(),
                            storage: role.storage(),
                            declared_type: role.contract().declared_type().to_string(),
                            implementers,
                        }
                    })
                    .collect()
            })
    }

    pub(super) fn serialized_owner_type_id(
        &self,
        owner: ReferenceFieldOwner<'_>,
    ) -> Result<u64, EditorStateError> {
        match owner {
            ReferenceFieldOwner::Script(script) => self
                .find_script_behavior(script)
                .map(|behavior| behavior.type_id)
                .ok_or_else(|| EditorStateError::MissingScriptBehavior(script.to_string())),
            ReferenceFieldOwner::Component(component) => {
                let descriptor = self
                    .find_component_descriptor(component)
                    .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
                let full_name = descriptor
                    .key
                    .as_str()
                    .strip_prefix("script://GameAssembly/")
                    .ok_or_else(|| {
                        owner.invalid(
                            "",
                            "",
                            "component reference fields require a script://GameAssembly field-map owner",
                        )
                    })?;
                Ok(xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0))
            }
        }
    }

    pub(super) fn reference_root_type(
        &self,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        segments: &[FieldPathSeg],
    ) -> Result<FieldType, EditorStateError> {
        let root_name =
            root_field_name(segments).map_err(|message| owner.invalid(field, "", message))?;
        let fields: &[FieldDescriptor] = match owner {
            ReferenceFieldOwner::Component(component) => {
                &self
                    .find_component_descriptor(component)
                    .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?
                    .fields
            }
            ReferenceFieldOwner::Script(script) => {
                &self
                    .find_script_behavior(script)
                    .ok_or_else(|| EditorStateError::MissingScriptBehavior(script.to_string()))?
                    .descriptor
                    .fields
            }
        };
        let root = fields
            .iter()
            .find(|candidate| candidate.name == root_name)
            .ok_or_else(|| {
                owner.invalid(
                    field,
                    "",
                    "reference field root is absent from the descriptor",
                )
            })?;
        Ok(root.ty.clone())
    }

    pub(super) fn commit_plain_reference_edit(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        next_node: crate::state::Node,
    ) -> Result<(), EditorStateError> {
        let index = self
            .nodes
            .iter()
            .position(|node| node.id == node_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {}.", owner.name());
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {label_name} {}.{field}", owner.name()),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub(super) fn commit_instance_reference_edit(
        &mut self,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        next_effective: crate::state::Node,
        meta: &ExpansionMeta,
        segments: &[FieldPathSeg],
        verb: &str,
    ) -> Result<(), EditorStateError> {
        let root_index = self
            .nodes
            .iter()
            .position(|node| node.id == meta.instance_root_id)
            .ok_or(EditorStateError::NoSelectedNode)?;
        let root_field =
            root_field_name(segments).map_err(|message| owner.invalid(field, "", message))?;
        let next_table = owner_table(&next_effective, owner)?;
        let baseline_owners = match owner {
            ReferenceFieldOwner::Component(_) => &meta.source_baseline_components,
            ReferenceFieldOwner::Script(_) => &meta.source_baseline_scripts,
        };
        let baseline_table = baseline_owners
            .get(owner.name())
            .and_then(acacia_binary::Value::as_table);
        let mut overrides = v1_override_delta(
            self.nodes[root_index].overrides.as_ref(),
            &meta.instance_root_id,
        )?;
        match next_table.get(root_field) {
            Some(value)
                if baseline_table.and_then(|table| table.get(root_field)) != Some(value) =>
            {
                set_override_owner_field(
                    &mut overrides,
                    &meta.source_node_key,
                    owner.section(),
                    owner.name(),
                    root_field,
                    value.clone(),
                )
            }
            _ => remove_override_owner_field(
                &mut overrides,
                &meta.source_node_key,
                owner.section(),
                owner.name(),
                root_field,
            ),
        }
        if next_effective.refs == meta.source_baseline_refs {
            remove_override_refs(&mut overrides, &meta.source_node_key);
        } else {
            let refs = acacia_binary::to_value(next_effective.refs.clone()).map_err(|error| {
                owner.invalid(field, "", format!("serialized-reference override: {error}"))
            })?;
            set_override_refs(&mut overrides, &meta.source_node_key, refs);
        }
        prune_overrides(&mut overrides);
        let next_overrides = (!overrides.is_empty()).then_some(overrides);
        if next_overrides == self.nodes[root_index].overrides {
            return Ok(());
        }
        let mut next_root = self.nodes[root_index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[root_index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[root_index] = next_root;
        after.viewport_status = format!("{verb} {label_name} {}.", owner.name());
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("{verb} {label_name} {}.{field}", owner.name()),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub(in crate::state) fn sweep_unreachable_references(
        &self,
        node: &mut crate::state::Node,
    ) -> Result<(), String> {
        let mut roots = VecDeque::new();
        for component in node.components.keys() {
            if component == DISABLED_COMPONENT_KEY {
                continue;
            }
            let Some(descriptor) = self.find_component_descriptor(component) else {
                if node.refs.is_empty() {
                    continue;
                }
                return Err(format!(
                    "component {component:?} has no descriptor; reference reachability is unknown"
                ));
            };
            if !descriptor
                .fields
                .iter()
                .any(|field| field.ty.contains_reference())
            {
                continue;
            }
            let roles = self
                .component_reference_roles(node, component)
                .map_err(|error| error.to_string())?;
            for role in roles {
                self.validate_editor_reference_role(
                    ReferenceFieldOwner::Component(component),
                    &role,
                )?;
                enqueue_editor_reference_root(node, &role, &mut roots)?;
            }
        }
        for script in node.scripts.keys() {
            let Some(behavior) = self.find_script_behavior(script) else {
                if node.refs.is_empty() {
                    continue;
                }
                return Err(format!(
                    "script {script:?} has no behavior descriptor; reference reachability is unknown"
                ));
            };
            if !behavior
                .descriptor
                .fields
                .iter()
                .any(|field| field.ty.contains_reference())
            {
                continue;
            }
            let roles = self
                .script_reference_roles(node, script)
                .map_err(|error| error.to_string())?;
            for role in roles {
                self.validate_editor_reference_role(ReferenceFieldOwner::Script(script), &role)?;
                enqueue_editor_reference_root(node, &role, &mut roots)?;
            }
        }
        if roots.is_empty() {
            node.refs = SerializedReferenceTable::new();
            return Ok(());
        }
        let schema = self
            .reference_schema
            .as_ref()
            .ok_or_else(|| "field-map reference schema is unavailable".to_string())?;
        let mut reachable = HashSet::new();
        while let Some(rid) = roots.pop_front() {
            if !reachable.insert(rid) {
                continue;
            }
            let entry = node
                .refs
                .get(rid)
                .ok_or_else(|| format!("serialized-reference root targets missing RID {rid}"))?;
            let payload = ReferencePayload::new(entry.fixed().to_vec(), entry.dynamic().clone());
            let roles = schema
                .owner_payload_reference_roles(
                    SerializedTypeOwnerKind::Reference,
                    entry.type_id(),
                    &payload,
                )
                .map_err(|error| error.to_string())?;
            for role in roles {
                let target = role.target().get();
                if target == 0 {
                    continue;
                }
                let target_entry = node.refs.get(target).ok_or_else(|| {
                    format!("serialized-reference RID {rid} targets missing RID {target}")
                })?;
                if !role.contract().accepts(target_entry.type_id()) {
                    return Err(format!(
                        "serialized-reference RID {rid} targets RID {target} with disallowed type ID {}",
                        target_entry.type_id()
                    ));
                }
                roots.push_back(target);
            }
        }
        let retained = node
            .refs
            .entries()
            .filter(|(rid, _)| reachable.contains(rid))
            .map(|(rid, entry)| (rid, entry.clone()))
            .collect::<Vec<_>>();
        let mut swept = SerializedReferenceTable::new();
        for (rid, entry) in retained {
            swept.insert(rid, entry)?;
        }
        node.refs = swept;
        Ok(())
    }

    fn validate_editor_reference_role(
        &self,
        owner: ReferenceFieldOwner<'_>,
        role: &EditorReferenceRole,
    ) -> Result<(), String> {
        let segments = parse_field_path(&role.path).ok_or_else(|| {
            format!(
                "authoritative reference role has malformed path {:?}",
                role.path
            )
        })?;
        let root_type = self
            .reference_root_type(owner, &role.path, &segments)
            .map_err(|error| error.to_string())?;
        let descriptor = match resolve_leaf_type(&root_type, &segments[1..]) {
            Some(FieldType::Reference { contract }) => contract,
            _ => {
                return Err(format!(
                    "authoritative reference role {:?} has no matching descriptor leaf",
                    role.path
                ))
            }
        };
        let mut descriptor_implementers = descriptor
            .implementers
            .iter()
            .map(|implementer| (implementer.type_id, implementer.full_name.as_str()))
            .collect::<Vec<_>>();
        descriptor_implementers.sort_unstable();
        let mut authoritative_implementers = role
            .implementers
            .iter()
            .map(|implementer| (implementer.type_id, implementer.full_name.as_str()))
            .collect::<Vec<_>>();
        authoritative_implementers.sort_unstable();
        if descriptor.declared_type != role.declared_type
            || descriptor_implementers != authoritative_implementers
        {
            return Err(format!(
                "descriptor reference contract {} does not match authoritative field-map contract {}",
                descriptor.declared_type, role.declared_type
            ));
        }
        Ok(())
    }
}
