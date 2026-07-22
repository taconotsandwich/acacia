use super::*;

impl EditorState {
    pub fn set_reference_editor_metadata(&mut self, metadata: SerializedReferenceEditorMetadata) {
        self.reference_type_defaults = metadata
            .type_defaults
            .into_iter()
            .map(|entry| (entry.type_id, entry))
            .collect();
        self.reference_owner_layouts = metadata.owner_layouts;
        self.reference_schema = Some(metadata.schema);
    }

    pub fn validate_and_sweep_reference_graphs(&mut self) -> Result<(), EditorStateError> {
        self.rebuild_expanded();
        let mut next_nodes = self.nodes.clone();
        for node in next_nodes.iter_mut().filter(|node| node.instance.is_none()) {
            self.sweep_unreachable_references(node).map_err(|message| {
                EditorStateError::InvalidReferenceGraph {
                    node_id: node.id.clone(),
                    message,
                }
            })?;
        }

        let instance_nodes = self
            .expanded_nodes
            .iter()
            .filter_map(|node| {
                self.expansion
                    .get(&node.id)
                    .cloned()
                    .map(|meta| (node.clone(), meta))
            })
            .collect::<Vec<_>>();
        for (mut effective, meta) in instance_nodes {
            self.sweep_unreachable_references(&mut effective)
                .map_err(|message| EditorStateError::InvalidReferenceGraph {
                    node_id: effective.id.clone(),
                    message,
                })?;
            let root = next_nodes
                .iter_mut()
                .find(|node| node.id == meta.instance_root_id)
                .ok_or_else(|| EditorStateError::InvalidNodeId(meta.instance_root_id.clone()))?;
            let mut overrides = v1_override_delta(root.overrides.as_ref(), &meta.instance_root_id)?;
            if effective.refs == meta.source_baseline_refs {
                remove_override_refs(&mut overrides, &meta.source_node_key);
            } else {
                let refs = acacia_binary::to_value(effective.refs).map_err(|error| {
                    EditorStateError::InvalidReferenceGraph {
                        node_id: meta.instance_root_id.clone(),
                        message: format!("serialized-reference override: {error}"),
                    }
                })?;
                set_override_refs(&mut overrides, &meta.source_node_key, refs);
            }
            prune_overrides(&mut overrides);
            root.overrides = (!overrides.is_empty()).then_some(overrides);
            root.refresh_inspector_fields();
        }

        if next_nodes != self.nodes {
            self.nodes = next_nodes;
            self.rebuild_expanded();
        }
        Ok(())
    }

    pub fn set_node_component_reference_type(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Result<(), EditorStateError> {
        self.set_node_reference_type(
            node_id,
            ReferenceFieldOwner::Component(component),
            field,
            type_id,
        )
    }

    pub fn set_node_script_reference_type(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Result<(), EditorStateError> {
        self.set_node_reference_type(node_id, ReferenceFieldOwner::Script(script), field, type_id)
    }

    pub(crate) fn component_reference_value(
        &self,
        node_id: &str,
        component: &str,
        field: &str,
    ) -> Result<SerializedReferenceFieldValue, EditorStateError> {
        let node = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .or_else(|| self.nodes.iter().find(|node| node.id == node_id))
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let role = self
            .component_reference_roles(node, component)?
            .into_iter()
            .find(|role| role.path == field)
            .ok_or_else(|| {
                invalid_component_input(
                    component,
                    field,
                    "",
                    "field-map metadata has no serialized-reference role at this path",
                )
            })?;
        Ok(SerializedReferenceFieldValue {
            reference_id: role.target,
            concrete_type_id: (role.target != 0)
                .then(|| {
                    node.refs
                        .get(role.target)
                        .map(SerializedReferenceEntry::type_id)
                })
                .flatten(),
            declared_type: role.declared_type,
        })
    }

    pub(in crate::state) fn mutate_node_component_reference_collection(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        element_type: &FieldType,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        self.mutate_node_reference_collection(
            node_id,
            ReferenceFieldOwner::Component(component),
            path,
            element_type,
            op,
        )
    }

    pub(in crate::state) fn mutate_node_script_reference_collection(
        &mut self,
        node_id: &str,
        script: &str,
        path: &str,
        element_type: &FieldType,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        self.mutate_node_reference_collection(
            node_id,
            ReferenceFieldOwner::Script(script),
            path,
            element_type,
            op,
        )
    }

    pub(in crate::state) fn try_remove_instance_component_with_reference_graph(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> Result<bool, EditorStateError> {
        self.try_change_instance_owner_with_reference_graph(
            node_id,
            ReferenceFieldOwner::Component(component),
            None,
            "removed_components",
            "Remove",
        )
    }

    pub(in crate::state) fn try_reset_instance_component_with_reference_graph(
        &mut self,
        node_id: &str,
        component: &str,
        replacement: acacia_binary::Table,
    ) -> Result<bool, EditorStateError> {
        self.try_change_instance_owner_with_reference_graph(
            node_id,
            ReferenceFieldOwner::Component(component),
            Some(replacement),
            "removed_components",
            "Reset",
        )
    }

    pub(in crate::state) fn try_detach_instance_script_with_reference_graph(
        &mut self,
        node_id: &str,
        script: &str,
    ) -> Result<bool, EditorStateError> {
        self.try_change_instance_owner_with_reference_graph(
            node_id,
            ReferenceFieldOwner::Script(script),
            None,
            "removed_scripts",
            "Detach",
        )
    }

    fn try_change_instance_owner_with_reference_graph(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        replacement: Option<acacia_binary::Table>,
        structural_field: &str,
        verb: &str,
    ) -> Result<bool, EditorStateError> {
        let Some(meta) = self.expansion.get(node_id).cloned() else {
            return Ok(false);
        };
        let mut effective = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .cloned()
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let owners = match owner {
            ReferenceFieldOwner::Component(_) => &mut effective.components,
            ReferenceFieldOwner::Script(_) => &mut effective.scripts,
        };
        if !owners.contains_key(owner.name()) {
            return Err(match owner {
                ReferenceFieldOwner::Component(component) => {
                    EditorStateError::ComponentNotAttached(component.to_string())
                }
                ReferenceFieldOwner::Script(script) => EditorStateError::UnknownScript {
                    script: script.to_string(),
                },
            });
        }
        match &replacement {
            Some(table) => {
                owners.insert(
                    owner.name().to_string(),
                    acacia_binary::Value::Table(table.clone()),
                );
            }
            None => {
                owners.remove(owner.name());
            }
        }
        self.sweep_unreachable_references(&mut effective)
            .map_err(|message| owner.invalid("", "", message))?;

        let root_index = self
            .nodes
            .iter()
            .position(|node| node.id == meta.instance_root_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(meta.instance_root_id.clone()))?;
        let mut overrides = v1_override_delta(
            self.nodes[root_index].overrides.as_ref(),
            &meta.instance_root_id,
        )?;
        let removed = replacement.is_none();
        set_override_owner_removed(
            &mut overrides,
            &meta.source_node_key,
            structural_field,
            owner.name(),
            removed,
        );
        match replacement {
            None => remove_override_owner(
                &mut overrides,
                &meta.source_node_key,
                owner.section(),
                owner.name(),
            ),
            Some(table) => {
                let baseline = match owner {
                    ReferenceFieldOwner::Component(_) => &meta.source_baseline_components,
                    ReferenceFieldOwner::Script(_) => &meta.source_baseline_scripts,
                }
                .get(owner.name())
                .and_then(acacia_binary::Value::as_table);
                if baseline == Some(&table) {
                    remove_override_owner(
                        &mut overrides,
                        &meta.source_node_key,
                        owner.section(),
                        owner.name(),
                    );
                } else {
                    set_override_owner_table(
                        &mut overrides,
                        &meta.source_node_key,
                        owner.section(),
                        owner.name(),
                        table,
                    );
                }
            }
        }
        if effective.refs == meta.source_baseline_refs {
            remove_override_refs(&mut overrides, &meta.source_node_key);
        } else {
            let refs = acacia_binary::to_value(effective.refs).map_err(|error| {
                owner.invalid("", "", format!("serialized-reference override: {error}"))
            })?;
            set_override_refs(&mut overrides, &meta.source_node_key, refs);
        }
        prune_overrides(&mut overrides);
        let next_overrides = (!overrides.is_empty()).then_some(overrides);
        if next_overrides == self.nodes[root_index].overrides {
            return Ok(true);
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
            label: format!("{verb} {label_name} {}", owner.name()),
            before: self.current_world_state(),
            after,
        });
        Ok(true)
    }

    fn mutate_node_reference_collection(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        path: &str,
        element_type: &FieldType,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        let segments = parse_field_path(path)
            .ok_or_else(|| owner.invalid(path, "", "malformed collection field path"))?;
        let root =
            root_field_name(&segments).map_err(|message| owner.invalid(path, "", message))?;
        let root_type = self.reference_root_type(owner, path, &segments)?;
        let meta = self.expansion.get(node_id).cloned();
        let current = if meta.is_some() {
            self.expanded_nodes
                .iter()
                .find(|node| node.id == node_id)
                .cloned()
        } else {
            self.nodes.iter().find(|node| node.id == node_id).cloned()
        }
        .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .cloned()
            .ok_or_else(|| owner.invalid(path, "", "field-map owner layout is unavailable"))?;
        let dynamic_layout = layout
            .dynamic_fields
            .iter()
            .filter(|field| {
                field.name == path
                    || path
                        .strip_prefix(&field.name)
                        .is_some_and(|tail| tail.starts_with('.') || tail.starts_with('['))
            })
            .max_by_key(|field| field.name.len())
            .cloned()
            .ok_or_else(|| {
                owner.invalid(
                    path,
                    "",
                    "reference collection is absent from the authoritative dynamic layout",
                )
            })?;
        let schema = self
            .reference_schema
            .clone()
            .ok_or_else(|| owner.invalid(path, "", "field-map reference schema is unavailable"))?;
        let mut next = current.clone();
        {
            let table = owner_table_mut(&mut next, owner)?;
            if segments.len() == 1 && !table.contains_key(root) {
                table.insert(root.to_string(), acacia_binary::Value::Array(Vec::new()));
            }
            let array = array_at_path(table, &segments)
                .map_err(|message| owner.invalid(path, "", message))?;
            match op {
                ComponentArrayOp::Insert => array.push(default_value_for_type(element_type)),
                ComponentArrayOp::Remove(index) => {
                    if index >= array.len() {
                        return Err(owner.invalid(path, "", "collection index is out of bounds"));
                    }
                    array.remove(index);
                }
                ComponentArrayOp::Move { from, to } => {
                    if from >= array.len() || to >= array.len() {
                        return Err(owner.invalid(path, "", "collection index is out of bounds"));
                    }
                    let value = array.remove(from);
                    array.insert(to, value);
                }
            }
            let authored = table_value(table, &dynamic_layout.name)
                .ok_or_else(|| owner.invalid(path, "", "collection root is absent"))?;
            let bytes = dynamic_value_to_binary(authored, &dynamic_layout).ok_or_else(|| {
                owner.invalid(
                    path,
                    "",
                    "collection edit violates its authoritative dynamic layout",
                )
            })?;
            let canonical = dynamic_binary_to_value(&bytes, &dynamic_layout).ok_or_else(|| {
                owner.invalid(
                    path,
                    "",
                    "canonical collection payload could not be decoded",
                )
            })?;
            set_table_path_value(
                table,
                &dynamic_layout.name,
                expand_flattened_aggregate_paths(canonical)
                    .map_err(|message| owner.invalid(path, "", message))?,
            )
            .map_err(|message| owner.invalid(path, "", message))?;
        }
        let payload = encode_owner_payload(&layout, owner_table(&next, owner)?)
            .map_err(|message| owner.invalid(path, "", message))?;
        let roles = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, owner_type_id, &payload)
            .map_err(|error| owner.invalid(path, "", error.to_string()))?;
        validate_collection_role_contracts(
            &dynamic_layout.name,
            &root_type,
            &roles,
            &schema,
            &next.refs,
        )
        .map_err(|message| owner.invalid(path, "", message))?;
        self.sweep_unreachable_references(&mut next)
            .map_err(|message| owner.invalid(path, "", message))?;
        if next.components == current.components
            && next.scripts == current.scripts
            && next.refs == current.refs
        {
            return Ok(());
        }
        next.refresh_inspector_fields();
        match meta {
            None => self.commit_plain_reference_edit(node_id, owner, path, next),
            Some(meta) => {
                self.commit_instance_reference_edit(owner, path, next, &meta, &segments, "Override")
            }
        }
    }
}
