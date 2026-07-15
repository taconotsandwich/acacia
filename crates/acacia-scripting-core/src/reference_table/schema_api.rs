impl ReferenceSchema {
    pub(crate) fn empty() -> Self {
        Self {
            owner_layouts: HashMap::new(),
            reference_layouts: BTreeMap::new(),
            reference_aliases: HashMap::new(),
            contracts: Vec::new(),
            bindings: HashMap::new(),
            build_error: None,
        }
    }

    pub(crate) fn from_field_map(resource: &FieldMapResource) -> Self {
        let mut schema = Self::empty();
        if let Some(error) = resource.script_metadata_error() {
            schema.build_error = Some(error.to_owned());
        }
        if let Some(error) = resource.reference_metadata_error() {
            schema.build_error.get_or_insert_with(|| error.to_owned());
        }
        let mut fingerprint_signatures = HashMap::<u64, Vec<u8>>::new();

        for entry in resource.script_types() {
            schema.owner_layouts.insert(
                (SerializedTypeOwnerKind::Script, entry.type_id),
                entry.clone(),
            );
            for alias in &entry.type_aliases {
                schema
                    .owner_layouts
                    .insert((SerializedTypeOwnerKind::Script, *alias), entry.clone());
            }
        }

        for entry in resource.reference_types() {
            let canonical_type_id = entry.field_blob.type_id;
            let shipped_layout_id = ReferenceLayoutId(entry.field_blob.layout_fingerprint);
            let (layout_id, canonical_signature) = match reference_layout_fingerprint(
                resource, entry,
            ) {
                Ok((computed_layout_id, signature)) => {
                    if shipped_layout_id.get() == 0 {
                        schema.build_error.get_or_insert_with(|| {
                            format!(
                                "reference type {:?} ships reserved zero layout fingerprint",
                                entry.full_name
                            )
                        });
                        (ReferenceLayoutId(0), Vec::new())
                    } else if computed_layout_id != shipped_layout_id {
                        schema.build_error.get_or_insert_with(|| {
                            format!(
                                "reference type {:?} ships layout fingerprint {:#018x}, computed {:#018x}",
                                entry.full_name,
                                shipped_layout_id.get(),
                                computed_layout_id.get()
                            )
                        });
                        (ReferenceLayoutId(0), Vec::new())
                    } else {
                        if let Err(error) = record_layout_signature(
                            &mut fingerprint_signatures,
                            shipped_layout_id,
                            signature.clone(),
                            &entry.full_name,
                        ) {
                            schema.build_error.get_or_insert(error);
                        }
                        (shipped_layout_id, signature)
                    }
                }
                Err(error) => {
                    schema.build_error.get_or_insert(error);
                    (ReferenceLayoutId(0), Vec::new())
                }
            };
            let layout = ReferenceTypeLayout {
                canonical_type_id,
                layout_id,
                canonical_signature,
                full_name: entry.full_name.clone(),
                factory_eligible: entry.factory_eligible,
                field_blob: entry.field_blob.clone(),
            };
            schema.owner_layouts.insert(
                (SerializedTypeOwnerKind::Reference, canonical_type_id),
                entry.field_blob.clone(),
            );
            for alias in &entry.field_blob.type_aliases {
                schema.reference_aliases.insert(*alias, canonical_type_id);
                schema.owner_layouts.insert(
                    (SerializedTypeOwnerKind::Reference, *alias),
                    entry.field_blob.clone(),
                );
            }
            schema.reference_layouts.insert(canonical_type_id, layout);
        }

        schema.contracts = resource
            .reference_contracts()
            .map(|contract| {
                let implementations = contract
                    .implementers
                    .iter()
                    .map(|implementer| {
                        let canonical_type_id = schema
                            .canonical_reference_type_id(implementer.type_id)
                            .unwrap_or(implementer.type_id);
                        (
                            canonical_type_id,
                            ReferenceImplementation {
                                concrete_type_id: canonical_type_id,
                                layout_id: schema
                                    .reference_layout(canonical_type_id)
                                    .map(|layout| layout.layout_id)
                                    .unwrap_or(ReferenceLayoutId(0)),
                            },
                        )
                    })
                    .collect();
                ReferenceRoleContract {
                    declared_type: contract.declared_type.clone(),
                    implementations,
                }
            })
            .collect();

        for binding in resource.reference_bindings() {
            schema.bindings.insert(
                ReferenceBindingKey {
                    owner_kind: binding.owner_kind,
                    owner_type_id: binding.owner_type_id,
                    field_name: binding.field_name.clone(),
                    role: binding.role.clone(),
                },
                usize::from(binding.contract_id.0),
            );
        }

        if let Err(error) = validate_reference_schema_graph(resource, &schema) {
            schema.build_error.get_or_insert(error);
        }

        schema
    }

    pub fn is_empty(&self) -> bool {
        self.reference_layouts.is_empty() && self.bindings.is_empty()
    }

    pub fn canonical_network_digest(&self) -> Result<ReferenceSchemaDigest, ReferenceTableError> {
        self.ensure_valid()?;

        let contract_signatures = self
            .contracts
            .iter()
            .map(reference_contract_signature)
            .collect::<Result<Vec<_>, _>>()?;
        let mut canonical_contracts = contract_signatures.iter().collect::<Vec<_>>();
        canonical_contracts.sort_unstable();

        let mut bytes = Vec::new();
        push_network_string(&mut bytes, "acacia-reference-schema-v1")?;

        push_network_len(&mut bytes, self.reference_layouts.len())?;
        for layout in self.reference_layouts.values() {
            bytes.extend_from_slice(&layout.canonical_type_id.to_le_bytes());
            bytes.extend_from_slice(&layout.layout_id.get().to_le_bytes());
            push_network_bytes(&mut bytes, &layout.canonical_signature)?;
            push_network_string(&mut bytes, &layout.full_name)?;
            bytes.push(u8::from(layout.factory_eligible));
        }

        let mut aliases = self.reference_aliases.iter().collect::<Vec<_>>();
        aliases.sort_unstable_by_key(|(alias, canonical)| (**alias, **canonical));
        push_network_len(&mut bytes, aliases.len())?;
        for (alias, canonical) in aliases {
            bytes.extend_from_slice(&alias.to_le_bytes());
            bytes.extend_from_slice(&canonical.to_le_bytes());
        }

        push_network_len(&mut bytes, canonical_contracts.len())?;
        for contract in canonical_contracts {
            push_network_bytes(&mut bytes, contract)?;
        }

        let mut bindings = self.bindings.iter().collect::<Vec<_>>();
        bindings.sort_unstable_by(|(left, _), (right, _)| {
            reference_binding_sort_key(left).cmp(&reference_binding_sort_key(right))
        });
        push_network_len(&mut bytes, bindings.len())?;
        for (key, contract_id) in bindings {
            push_reference_binding_key(&mut bytes, key)?;
            let contract = contract_signatures.get(*contract_id).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!(
                    "reference binding for {:?} type {:#018x} field {:?} names absent contract {contract_id}",
                    key.owner_kind, key.owner_type_id, key.field_name
                ))
            })?;
            push_network_bytes(&mut bytes, contract)?;
        }

        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(&bytes);
        Ok(ReferenceSchemaDigest(hasher.digest128()))
    }

    pub fn reference_layout_id(&self, concrete_type_id: u64) -> Option<ReferenceLayoutId> {
        self.reference_layout(concrete_type_id)
            .map(|layout| layout.layout_id)
    }

    pub fn reference_type_name(&self, concrete_type_id: u64) -> Option<&str> {
        self.reference_layout(concrete_type_id)
            .map(|layout| layout.full_name.as_str())
    }

    pub fn canonicalize_reference_payload(
        &self,
        concrete_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<(u64, ReferencePayload), ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        let canonical_type_id = layout.canonical_type_id;
        let mut canonical_dynamic = BTreeMap::new();
        let mut sources = BTreeMap::<String, String>::new();

        for (authored_name, bytes) in payload.dynamic() {
            let mut matches = layout.field_blob.dynamic_fields.iter().filter(|field| {
                field.name == *authored_name
                    || field.aliases.iter().any(|alias| alias == authored_name)
            });
            let field =
                matches
                    .next()
                    .ok_or_else(|| ReferenceTableError::UnexpectedDynamicField {
                        owner_kind: SerializedTypeOwnerKind::Reference,
                        owner_type_id: canonical_type_id,
                        field_name: authored_name.clone(),
                    })?;
            if matches.next().is_some() {
                return Err(ReferenceTableError::InvalidSchema(format!(
                    "reference type {:?} dynamic key {:?} resolves to multiple canonical fields",
                    layout.full_name, authored_name
                )));
            }
            if let Some(previous) = sources.insert(field.name.clone(), authored_name.clone()) {
                return Err(ReferenceTableError::DynamicFieldAliasConflict {
                    owner_type_id: canonical_type_id,
                    field_name: field.name.clone(),
                    first: previous,
                    second: authored_name.clone(),
                });
            }
            canonical_dynamic.insert(field.name.clone(), bytes.clone());
        }

        let canonical = ReferencePayload::new(payload.fixed().to_vec(), canonical_dynamic);
        self.validate_owner_payload(
            SerializedTypeOwnerKind::Reference,
            canonical_type_id,
            &canonical,
        )?;
        Ok((canonical_type_id, canonical))
    }

    pub fn dynamic_field_contains_reference(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
    ) -> Result<bool, ReferenceTableError> {
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        layout
            .dynamic_fields
            .iter()
            .find(|field| field.name == field_name)
            .map(DynamicFieldEntry::contains_reference_rid)
            .ok_or_else(|| ReferenceTableError::UnknownMutationField {
                owner_kind,
                owner_type_id,
                field_name: field_name.to_owned(),
            })
    }

    pub fn owner_payload_reference_roles(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferencePayloadRole>, ReferenceTableError> {
        let links = self.validate_owner_payload(owner_kind, owner_type_id, payload)?;
        links
            .into_iter()
            .map(|link| {
                let contract = self
                    .contracts
                    .get(link.contract_id)
                    .cloned()
                    .ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "reference payload role {:?} names absent contract {}",
                            link.slot, link.contract_id
                        ))
                    })?;
                Ok(ReferencePayloadRole { link, contract })
            })
            .collect()
    }

    pub fn owner_reference_role_contracts(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    ) -> Result<Vec<ReferenceOwnerRoleContract>, ReferenceTableError> {
        self.ensure_valid()?;
        let canonical_owner_type_id = self.canonical_owner_type_id(owner_kind, owner_type_id)?;
        let mut roles = self
            .bindings
            .iter()
            .filter(|(key, _)| {
                key.owner_kind == owner_kind && key.owner_type_id == canonical_owner_type_id
            })
            .map(|(key, contract_id)| {
                let contract = self.contracts.get(*contract_id).cloned().ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "reference binding for {owner_kind:?} type {canonical_owner_type_id:#018x} field {:?} names absent contract {contract_id}",
                        key.field_name
                    ))
                })?;
                Ok(ReferenceOwnerRoleContract {
                    field_name: key.field_name.clone(),
                    role: key.role.clone(),
                    contract,
                })
            })
            .collect::<Result<Vec<_>, ReferenceTableError>>()?;
        roles.sort_by(|left, right| {
            left.field_name.cmp(&right.field_name).then_with(|| {
                reference_field_role_sort_key(&left.role)
                    .cmp(&reference_field_role_sort_key(&right.role))
            })
        });
        Ok(roles)
    }

    pub fn present_owner_reference_targets(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceId>, ReferenceTableError> {
        Ok(self
            .validate_owner_payload_inner(owner_kind, owner_type_id, payload, false)?
            .into_iter()
            .map(|link| link.target)
            .filter(|target| !target.is_null())
            .collect())
    }

    pub fn replace_owner_payload_reference(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
        slot: &ReferenceEdgeSlot,
        replacement: ReferenceRoleReplacement,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        let links = self.validate_owner_payload(owner_kind, owner_type_id, payload)?;
        let mut matches = links.iter().filter(|link| link.slot() == slot);
        let link = matches.next().ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} payload has no reference role {slot:?}"
            ))
        })?;
        if matches.next().is_some() {
            return Err(ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} payload repeats reference role {slot:?}"
            )));
        }
        let contract = self.contracts.get(link.contract_id).ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "reference payload role {slot:?} names absent contract {}",
                link.contract_id
            ))
        })?;
        let replacement_id = match replacement {
            ReferenceRoleReplacement::Null => ReferenceId::NULL,
            ReferenceRoleReplacement::Reference {
                id,
                concrete_type_id,
            } => {
                if id.is_null() {
                    return Err(ReferenceTableError::NullReferenceId);
                }
                let canonical_type_id = self
                    .canonical_reference_type_id(concrete_type_id)
                    .unwrap_or(concrete_type_id);
                if !contract.accepts(canonical_type_id) {
                    return Err(ReferenceTableError::ContractMismatch {
                        source_id: None,
                        slot: Box::new(slot.clone()),
                        target: id,
                        declared_type: contract.declared_type.clone().into_boxed_str(),
                        actual_type: self
                            .reference_type_name(canonical_type_id)
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{canonical_type_id:#018x}"))
                            .into_boxed_str(),
                    });
                }
                id
            }
        };

        let mut replaced = payload.clone();
        let bytes = replacement_id.get().to_le_bytes();
        match link.slot() {
            ReferenceEdgeSlot::Fixed { .. } => write_role_rid(
                &mut replaced.fixed,
                link.byte_offset,
                &bytes,
                owner_kind,
                owner_type_id,
                slot,
            )?,
            ReferenceEdgeSlot::Dynamic { field, .. } => {
                let dynamic = replaced.dynamic.get_mut(field).ok_or_else(|| {
                    ReferenceTableError::MissingDynamicField {
                        owner_kind,
                        owner_type_id,
                        field_name: field.clone(),
                    }
                })?;
                write_role_rid(
                    dynamic,
                    link.byte_offset,
                    &bytes,
                    owner_kind,
                    owner_type_id,
                    slot,
                )?;
                let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
                    ReferenceTableError::UnknownSerializedType {
                        owner_kind,
                        owner_type_id,
                    },
                )?;
                let field_layout = layout
                    .dynamic_fields
                    .iter()
                    .find(|candidate| candidate.name == *field)
                    .ok_or_else(|| ReferenceTableError::UnknownMutationField {
                        owner_kind,
                        owner_type_id,
                        field_name: field.clone(),
                    })?;
                canonicalize_remapped_set(field_layout, dynamic)?;
            }
        }
        self.validate_owner_payload(owner_kind, owner_type_id, &replaced)?;
        Ok(replaced)
    }

    pub fn remap_owner_payload_references(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
        mut remap: impl FnMut(ReferenceId) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        let canonical_owner_type_id = layout.type_id;
        self.validate_owner_payload(owner_kind, canonical_owner_type_id, payload)?;

        let mut remapped = payload.clone();
        for field in &layout.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            remap_rid_at(&mut remapped.fixed, start, &mut |raw| {
                remap(ReferenceId::new(raw)?)
            })?;
        }

        for field in &layout.dynamic_fields {
            let bytes = remapped.dynamic.get_mut(&field.name).ok_or_else(|| {
                ReferenceTableError::MissingDynamicField {
                    owner_kind,
                    owner_type_id: canonical_owner_type_id,
                    field_name: field.name.clone(),
                }
            })?;
            let offsets =
                detached_dynamic_rid_offsets(owner_kind, canonical_owner_type_id, field, bytes)?;
            for offset in offsets {
                remap_rid_at(bytes, offset, &mut |raw| remap(ReferenceId::new(raw)?))?;
            }
            canonicalize_remapped_set(field, bytes)?;
        }

        self.validate_owner_payload(owner_kind, canonical_owner_type_id, &remapped)?;
        Ok(remapped)
    }
}
