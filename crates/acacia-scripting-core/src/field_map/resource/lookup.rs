impl FieldMapResource {
    pub fn validate_reference_reload_compatibility(&self, next: &Self) -> Result<(), String> {
        if self.reference_contracts == next.reference_contracts
            && self.reference_bindings == next.reference_bindings
            && self.reference_types == next.reference_types
        {
            return Ok(());
        }

        for (type_id, active) in &self.reference_types {
            if let Some(reloaded) = next.reference_types.get(type_id) {
                if active.field_blob.layout_fingerprint != reloaded.field_blob.layout_fingerprint {
                    return Err(format!(
                        "reference type {type_id:#018x} changed its woven layout fingerprint during live reload ({:#018x} to {:#018x})",
                        active.field_blob.layout_fingerprint,
                        reloaded.field_blob.layout_fingerprint
                    ));
                }
            }
        }

        Err(
            "reference schema changed during live reload while existing reference tables retain the active schema"
                .to_owned(),
        )
    }

    /// Look up field blob entry by type ID.
    pub fn get_by_id(&self, type_id: u64) -> Option<&FieldBlobEntry> {
        self.entries.get(&type_id).or_else(|| {
            self.alias_to_id
                .get(&type_id)
                .and_then(|canonical| self.entries.get(canonical))
        })
    }

    pub fn script_packet_layout_id(&self, type_id: u64) -> Result<u64, String> {
        let entry = self
            .get_by_id(type_id)
            .ok_or_else(|| format!("unknown script type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        self.script_packet_layout_ids
            .get(&entry.type_id)
            .copied()
            .ok_or_else(|| {
                format!(
                    "canonical script type {:#018x} has no packet layout",
                    entry.type_id
                )
            })
    }

    pub fn script_packet_field_ids(&self, type_id: u64) -> Result<&DeterministicFieldIds, String> {
        let entry = self
            .get_by_id(type_id)
            .ok_or_else(|| format!("unknown script type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        self.script_packet_fields
            .get(&entry.type_id)
            .ok_or_else(|| {
                format!(
                    "canonical script type {:#018x} has no packet field IDs",
                    entry.type_id
                )
            })
    }

    pub fn script_network_schema_id(&self, type_id: u64) -> Result<u64, String> {
        let entry = self
            .get_by_id(type_id)
            .ok_or_else(|| format!("unknown script type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        Ok(entry.network_schema_id)
    }

    pub fn reference_packet_field_ids(
        &self,
        type_id: u64,
    ) -> Result<&DeterministicFieldIds, String> {
        let entry = self
            .reference_type_by_id(type_id)
            .ok_or_else(|| format!("unknown reference type {type_id:#018x}"))?;
        if let Some(error) = &self.script_packet_metadata_error {
            return Err(error.clone());
        }
        self.reference_packet_fields
            .get(&entry.field_blob.type_id)
            .ok_or_else(|| {
                format!(
                    "canonical reference type {:#018x} has no packet field IDs",
                    entry.field_blob.type_id
                )
            })
    }

    #[cfg(test)]
    pub(crate) const fn script_packet_metadata_build_count(&self) -> usize {
        self.script_packet_metadata_build_count
    }

    /// Look up field blob entry by script type name.
    pub fn get_by_name(&self, name: &str) -> Option<&FieldBlobEntry> {
        self.name_to_id.get(name).and_then(|id| self.get_by_id(*id))
    }

    /// Resolve a concrete reference type by canonical or historical type ID.
    pub fn reference_type_by_id(&self, type_id: u64) -> Option<&ReferenceTypeEntry> {
        self.reference_types.get(&type_id).or_else(|| {
            self.reference_alias_to_id
                .get(&type_id)
                .and_then(|canonical| self.reference_types.get(canonical))
        })
    }

    /// Resolve a concrete reference type by canonical or historical FQN.
    pub fn reference_type_by_name(&self, full_name: &str) -> Option<&ReferenceTypeEntry> {
        if let Some(type_id) = self.reference_name_to_id.get(full_name) {
            return self.reference_type_by_id(*type_id);
        }
        let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
        self.reference_type_by_id(type_id)
    }

    pub fn reference_types(&self) -> impl ExactSizeIterator<Item = &ReferenceTypeEntry> {
        self.reference_types.values()
    }

    pub fn script_types(&self) -> impl ExactSizeIterator<Item = &FieldBlobEntry> {
        self.entries.values()
    }

    pub(crate) fn reference_contracts(&self) -> impl ExactSizeIterator<Item = &ReferenceContract> {
        self.reference_contracts.iter()
    }

    pub(crate) fn reference_bindings(&self) -> &[ReferenceBinding] {
        &self.reference_bindings
    }

    pub(crate) fn reference_metadata_error(&self) -> Option<&str> {
        self.reference_metadata_error.as_deref()
    }

    pub(crate) fn script_metadata_error(&self) -> Option<&str> {
        self.script_metadata_error.as_deref()
    }

    pub fn reference_schema(&self) -> Arc<ReferenceSchema> {
        Arc::clone(&self.reference_schema)
    }

    pub(crate) fn reference_contract_by_id(
        &self,
        contract_id: ReferenceContractId,
    ) -> Option<&ReferenceContract> {
        self.reference_contracts.get(usize::from(contract_id.0))
    }

    /// Look up the contract for one fixed RID slot.
    #[cfg(test)]
    pub(crate) fn fixed_reference_contract(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
    ) -> Option<&ReferenceContract> {
        self.reference_binding_contract(
            owner_kind,
            owner_type_id,
            field_name,
            &ReferenceFieldRole::Fixed,
        )
    }

    #[cfg(test)]
    fn reference_binding_contract(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: &ReferenceFieldRole,
    ) -> Option<&ReferenceContract> {
        let binding = self.reference_bindings.iter().find(|binding| {
            binding.owner_kind == owner_kind
                && binding.owner_type_id == owner_type_id
                && binding.field_name == field_name
                && &binding.role == role
        })?;
        self.reference_contracts
            .get(usize::from(binding.contract_id.0))
    }

    /// Resolve an authored script type name to the canonical name registered by
    /// the behavior manifest. Historical names are recognized only through the
    /// type-alias IDs carried by the field map.
    pub fn canonical_name_for_authored(&self, authored_name: &str) -> Option<&str> {
        if let Some((canonical_name, _)) = self.name_to_id.get_key_value(authored_name) {
            return Some(canonical_name.as_str());
        }

        let authored_id = xxhash_rust::xxh64::xxh64(authored_name.as_bytes(), 0);
        let canonical_id = self.alias_to_id.get(&authored_id)?;
        self.name_to_id
            .iter()
            .find_map(|(name, type_id)| (type_id == canonical_id).then_some(name.as_str()))
    }

}
