fn validate_reference_schema_graph(
    resource: &FieldMapResource,
    schema: &ReferenceSchema,
) -> Result<(), String> {
    let reference_types = resource
        .reference_types()
        .map(|entry| (entry.field_blob.type_id, entry))
        .collect::<BTreeMap<_, _>>();
    let canonical_ids = reference_types.keys().copied().collect::<BTreeSet<_>>();
    let mut concrete_types = BTreeSet::new();
    let mut full_names = BTreeSet::new();
    let mut aliases = HashMap::new();
    for (type_id, entry) in &reference_types {
        if *type_id == 0 {
            return Err("reference schema contains reserved concrete type ID zero".to_owned());
        }
        if entry.full_name.is_empty() || !full_names.insert(entry.full_name.as_str()) {
            return Err(format!(
                "reference schema repeats or omits the full name for concrete type {type_id:#018x}"
            ));
        }
        let layout_id = schema
            .reference_layout_id(*type_id)
            .ok_or_else(|| format!("reference type {type_id:#018x} has no canonical layout"))?;
        if layout_id.get() == 0 {
            return Err(format!(
                "reference type {type_id:#018x} has reserved layout ID zero"
            ));
        }
        concrete_types.insert((entry.full_name.clone(), *type_id));
        for alias in &entry.field_blob.type_aliases {
            if *alias == 0 || canonical_ids.contains(alias) {
                return Err(format!(
                    "reference type {type_id:#018x} has invalid alias {alias:#018x}"
                ));
            }
            if aliases.insert(*alias, *type_id).is_some() {
                return Err(format!(
                    "reference alias {alias:#018x} appears more than once"
                ));
            }
        }
    }

    let contracts = resource.reference_contracts().collect::<Vec<_>>();
    let mut contract_names = BTreeSet::new();
    let mut implementer_union = BTreeSet::new();
    for (contract_id, contract) in contracts.iter().enumerate() {
        if contract.declared_type.is_empty()
            || !contract_names.insert(contract.declared_type.as_str())
        {
            return Err(format!(
                "reference contract {contract_id} repeats or omits its declared type"
            ));
        }
        let mut contract_implementers = BTreeSet::new();
        for implementer in &contract.implementers {
            let entry = reference_types.get(&implementer.type_id).ok_or_else(|| {
                format!(
                    "reference contract {contract_id} names absent concrete type {:#018x}",
                    implementer.type_id
                )
            })?;
            if entry.full_name != implementer.full_name {
                return Err(format!(
                    "reference contract {contract_id} names concrete type {:#018x} as {:?}, expected {:?}",
                    implementer.type_id, implementer.full_name, entry.full_name
                ));
            }
            let identity = (implementer.full_name.clone(), implementer.type_id);
            if !contract_implementers.insert(identity.clone()) {
                return Err(format!(
                    "reference contract {contract_id} repeats concrete type {:#018x}",
                    implementer.type_id
                ));
            }
            implementer_union.insert(identity);
        }
    }
    if implementer_union != concrete_types {
        return Err(
            "reference types must exactly match the union of contract implementers".to_owned(),
        );
    }

    let mut expected_binding_keys = HashSet::new();
    for owner in resource.script_types() {
        collect_expected_reference_bindings(
            SerializedTypeOwnerKind::Script,
            owner.type_id,
            owner,
            &mut expected_binding_keys,
        )?;
    }
    for (owner_type_id, owner) in &reference_types {
        collect_expected_reference_bindings(
            SerializedTypeOwnerKind::Reference,
            *owner_type_id,
            &owner.field_blob,
            &mut expected_binding_keys,
        )?;
    }

    let mut used_contracts = BTreeSet::new();
    let mut binding_keys = HashSet::new();
    for binding in resource.reference_bindings() {
        let contract_id = usize::from(binding.contract_id.0);
        if contract_id >= contracts.len() {
            return Err(format!(
                "reference binding for field {:?} names absent contract {contract_id}",
                binding.field_name
            ));
        }
        used_contracts.insert(contract_id);
        let key = ReferenceBindingKey {
            owner_kind: binding.owner_kind,
            owner_type_id: binding.owner_type_id,
            field_name: binding.field_name.clone(),
            role: binding.role.clone(),
        };
        if !binding_keys.insert(key.clone()) {
            return Err(format!(
                "reference schema repeats a binding for {:?} type {:#018x} field {:?}",
                binding.owner_kind, binding.owner_type_id, binding.field_name
            ));
        }
        let owner_is_canonical = match binding.owner_kind {
            SerializedTypeOwnerKind::Script => resource
                .script_types()
                .any(|entry| entry.type_id == binding.owner_type_id),
            SerializedTypeOwnerKind::Reference => canonical_ids.contains(&binding.owner_type_id),
        };
        let owner_layout = owner_is_canonical
            .then(|| schema.owner_layout(binding.owner_kind, binding.owner_type_id))
            .flatten()
            .ok_or_else(|| {
                format!(
                    "reference binding names absent canonical {:?} owner {:#018x}",
                    binding.owner_kind, binding.owner_type_id
                )
            })?;
        if !reference_binding_matches_layout(owner_layout, &key) {
            return Err(format!(
                "reference binding for {:?} type {:#018x} field {:?} does not match a RID-bearing field role",
                binding.owner_kind, binding.owner_type_id, binding.field_name
            ));
        }
    }
    if binding_keys != expected_binding_keys {
        return Err(
            "reference bindings must exactly match every RID-bearing field role".to_owned(),
        );
    }
    if used_contracts.len() != contracts.len()
        || (0..contracts.len()).any(|contract_id| !used_contracts.contains(&contract_id))
    {
        return Err("reference schema contains an unused contract".to_owned());
    }
    Ok(())
}

fn collect_expected_reference_bindings(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    layout: &FieldBlobEntry,
    bindings: &mut HashSet<ReferenceBindingKey>,
) -> Result<(), String> {
    for field in &layout.fields {
        if field.type_tag == FIELD_TAG_REFERENCE_RID {
            insert_expected_reference_binding(
                bindings,
                ReferenceBindingKey {
                    owner_kind,
                    owner_type_id,
                    field_name: field.name.clone(),
                    role: ReferenceFieldRole::Fixed,
                },
            )?;
        }
    }

    for field in &layout.dynamic_fields {
        if field.kind == DynamicFieldKind::Dictionary
            && (field.key_tag == FIELD_TAG_REFERENCE_RID
                || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                    && field
                        .key_layout
                        .iter()
                        .any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)))
        {
            return Err(format!(
                "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                field.name
            ));
        }

        let (role, tag, aggregate) = match field.kind {
            DynamicFieldKind::Scalar | DynamicFieldKind::Dictionary => (
                DynamicReferenceRole::Value,
                field.value_tag,
                field.value_layout.as_slice(),
            ),
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => (
                DynamicReferenceRole::Element,
                field.element_tag,
                field.element_layout.as_slice(),
            ),
        };
        if tag == FIELD_TAG_REFERENCE_RID {
            insert_expected_reference_binding(
                bindings,
                ReferenceBindingKey {
                    owner_kind,
                    owner_type_id,
                    field_name: field.name.clone(),
                    role: ReferenceFieldRole::Dynamic {
                        role,
                        aggregate_path: None,
                    },
                },
            )?;
        } else if tag == DYNAMIC_TAG_AGGREGATE {
            for leaf in aggregate
                .iter()
                .filter(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)
            {
                insert_expected_reference_binding(
                    bindings,
                    ReferenceBindingKey {
                        owner_kind,
                        owner_type_id,
                        field_name: field.name.clone(),
                        role: ReferenceFieldRole::Dynamic {
                            role,
                            aggregate_path: Some(leaf.path.clone()),
                        },
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn insert_expected_reference_binding(
    bindings: &mut HashSet<ReferenceBindingKey>,
    key: ReferenceBindingKey,
) -> Result<(), String> {
    if bindings.insert(key.clone()) {
        return Ok(());
    }
    Err(format!(
        "reference schema repeats a RID-bearing role for {:?} type {:#018x} field {:?}",
        key.owner_kind, key.owner_type_id, key.field_name
    ))
}

fn reference_binding_matches_layout(layout: &FieldBlobEntry, key: &ReferenceBindingKey) -> bool {
    match &key.role {
        ReferenceFieldRole::Fixed => layout
            .fields
            .iter()
            .any(|field| field.name == key.field_name && field.type_tag == FIELD_TAG_REFERENCE_RID),
        ReferenceFieldRole::Dynamic {
            role,
            aggregate_path,
        } => {
            let Some(field) = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == key.field_name)
            else {
                return false;
            };
            let (tag, aggregate) = match (field.kind, role) {
                (
                    DynamicFieldKind::Scalar | DynamicFieldKind::Dictionary,
                    DynamicReferenceRole::Value,
                ) => (field.value_tag, field.value_layout.as_slice()),
                (
                    DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
                    DynamicReferenceRole::Element,
                ) => (field.element_tag, field.element_layout.as_slice()),
                _ => return false,
            };
            match aggregate_path {
                None => tag == FIELD_TAG_REFERENCE_RID,
                Some(path) => {
                    tag == DYNAMIC_TAG_AGGREGATE
                        && aggregate
                            .iter()
                            .any(|leaf| leaf.path == *path && leaf.tag == FIELD_TAG_REFERENCE_RID)
                }
            }
        }
    }
}

fn reference_contract_signature(
    contract: &ReferenceRoleContract,
) -> Result<Vec<u8>, ReferenceTableError> {
    let mut bytes = Vec::new();
    push_network_string(&mut bytes, &contract.declared_type)?;
    push_network_len(&mut bytes, contract.implementations.len())?;
    for implementation in contract.implementations.values() {
        bytes.extend_from_slice(&implementation.concrete_type_id.to_le_bytes());
        bytes.extend_from_slice(&implementation.layout_id.get().to_le_bytes());
    }
    Ok(bytes)
}

fn reference_binding_sort_key(key: &ReferenceBindingKey) -> (u8, u64, &str, u8, bool, &str) {
    let owner_kind = match key.owner_kind {
        SerializedTypeOwnerKind::Script => 0,
        SerializedTypeOwnerKind::Reference => 1,
    };
    let (role, aggregate_path) = match &key.role {
        ReferenceFieldRole::Fixed => (0, None),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path,
        } => (1, aggregate_path.as_deref()),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Value,
            aggregate_path,
        } => (2, aggregate_path.as_deref()),
    };
    (
        owner_kind,
        key.owner_type_id,
        &key.field_name,
        role,
        aggregate_path.is_some(),
        aggregate_path.unwrap_or(""),
    )
}

fn push_reference_binding_key(
    out: &mut Vec<u8>,
    key: &ReferenceBindingKey,
) -> Result<(), ReferenceTableError> {
    let (owner_kind, owner_type_id, field_name, role, has_aggregate_path, aggregate_path) =
        reference_binding_sort_key(key);
    out.push(owner_kind);
    out.extend_from_slice(&owner_type_id.to_le_bytes());
    push_network_string(out, field_name)?;
    out.push(role);
    out.push(u8::from(has_aggregate_path));
    if has_aggregate_path {
        push_network_string(out, aggregate_path)?;
    }
    Ok(())
}
