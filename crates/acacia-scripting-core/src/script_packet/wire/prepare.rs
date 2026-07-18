use super::core::*;
use super::owner::*;
use super::protocol::Digest128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrepareSourceRecord {
    pub owner: OwnerKey,
    pub expected_owner_revision: u64,
    pub expected_graph_revision: u64,
    pub external_table_owner_id: u64,
    pub patches_offset: u32,
    pub patch_count: u32,
    pub nodes_offset: u32,
    pub node_count: u32,
    pub node_fields_offset: u32,
    pub node_field_count: u32,
}

impl WireRecord for PrepareSourceRecord {
    const SIZE: usize = 96;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            expected_owner_revision: read_u64(bytes, 48)?,
            expected_graph_revision: read_u64(bytes, 56)?,
            external_table_owner_id: read_u64(bytes, 64)?,
            patches_offset: read_u32(bytes, 72)?,
            patch_count: read_u32(bytes, 76)?,
            nodes_offset: read_u32(bytes, 80)?,
            node_count: read_u32(bytes, 84)?,
            node_fields_offset: read_u32(bytes, 88)?,
            node_field_count: read_u32(bytes, 92)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.expected_owner_revision)?;
        write_u64(bytes, 56, self.expected_graph_revision)?;
        write_u64(bytes, 64, self.external_table_owner_id)?;
        write_u32(bytes, 72, self.patches_offset)?;
        write_u32(bytes, 76, self.patch_count)?;
        write_u32(bytes, 80, self.nodes_offset)?;
        write_u32(bytes, 84, self.node_count)?;
        write_u32(bytes, 88, self.node_fields_offset)?;
        write_u32(bytes, 92, self.node_field_count)?;
        Ok(())
    }
}

impl PrepareSourceRecord {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(
            self.expected_owner_revision,
            "PrepareSourceRecord.expected_owner_revision",
        )?;
        validate_nonzero(
            self.expected_graph_revision,
            "PrepareSourceRecord.expected_graph_revision",
        )?;
        validate_offset_pair(
            self.patches_offset,
            self.patch_count,
            "PrepareSourceRecord.patches",
        )?;
        validate_offset_pair(
            self.nodes_offset,
            self.node_count,
            "PrepareSourceRecord.nodes",
        )?;
        validate_offset_pair(
            self.node_fields_offset,
            self.node_field_count,
            "PrepareSourceRecord.node_fields",
        )?;
        ensure_limit(LimitKind::MutationPatches, self.patch_count as usize)?;
        ensure_limit(LimitKind::AdoptedNodes, self.node_count as usize)?;
        ensure_limit(LimitKind::NodeFields, self.node_field_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MutationPatch {
    pub field_id: u32,
    pub flags: u32,
    pub expected_field_revision: u64,
    pub replacement_offset: u32,
    pub replacement_length: u32,
}

impl WireRecord for MutationPatch {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 24, 8, "MutationPatch.reserved")?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            flags: read_u32(bytes, 4)?,
            expected_field_revision: read_u64(bytes, 8)?,
            replacement_offset: read_u32(bytes, 16)?,
            replacement_length: read_u32(bytes, 20)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u32(bytes, 4, self.flags)?;
        write_u64(bytes, 8, self.expected_field_revision)?;
        write_u32(bytes, 16, self.replacement_offset)?;
        write_u32(bytes, 20, self.replacement_length)?;
        Ok(())
    }
}

impl MutationPatch {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "MutationPatch.field_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PATCH_KNOWN_FLAGS),
            "mutation patch",
        )?;
        validate_nonzero(
            self.expected_field_revision,
            "MutationPatch.expected_field_revision",
        )?;
        validate_offset_pair(
            self.replacement_offset,
            self.replacement_length,
            "MutationPatch.replacement",
        )?;
        ensure_limit(
            LimitKind::DynamicFieldBytes,
            self.replacement_length as usize,
        )?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptionNode {
    pub local_reference_id: u32,
    pub dynamic_start: u32,
    pub concrete_type_id: u64,
    pub expected_layout_id: u64,
    pub fixed_offset: u32,
    pub fixed_length: u32,
    pub dynamic_count: u32,
}

impl WireRecord for AdoptionNode {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 36, 4, "AdoptionNode.reserved")?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            dynamic_start: read_u32(bytes, 4)?,
            concrete_type_id: read_u64(bytes, 8)?,
            expected_layout_id: read_u64(bytes, 16)?,
            fixed_offset: read_u32(bytes, 24)?,
            fixed_length: read_u32(bytes, 28)?,
            dynamic_count: read_u32(bytes, 32)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u32(bytes, 4, self.dynamic_start)?;
        write_u64(bytes, 8, self.concrete_type_id)?;
        write_u64(bytes, 16, self.expected_layout_id)?;
        write_u32(bytes, 24, self.fixed_offset)?;
        write_u32(bytes, 28, self.fixed_length)?;
        write_u32(bytes, 32, self.dynamic_count)?;
        Ok(())
    }
}

impl AdoptionNode {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "AdoptionNode.local_reference_id",
        )?;
        validate_nonzero(self.concrete_type_id, "AdoptionNode.concrete_type_id")?;
        validate_nonzero(self.expected_layout_id, "AdoptionNode.expected_layout_id")?;
        validate_offset_pair(self.fixed_offset, self.fixed_length, "AdoptionNode.fixed")?;
        ensure_limit(LimitKind::FixedBlobBytes, self.fixed_length as usize)?;
        ensure_limit(LimitKind::NodeFields, self.dynamic_count as usize)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptionField {
    pub local_reference_id: u32,
    pub field_id: u32,
    pub data_offset: u32,
    pub data_length: u32,
    pub flags: u32,
}

impl WireRecord for AdoptionField {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 20, 4, "AdoptionField.reserved")?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            field_id: read_u32(bytes, 4)?,
            data_offset: read_u32(bytes, 8)?,
            data_length: read_u32(bytes, 12)?,
            flags: read_u32(bytes, 16)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u32(bytes, 4, self.field_id)?;
        write_u32(bytes, 8, self.data_offset)?;
        write_u32(bytes, 12, self.data_length)?;
        write_u32(bytes, 16, self.flags)?;
        Ok(())
    }
}

impl AdoptionField {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "AdoptionField.local_reference_id",
        )?;
        validate_nonzero(u64::from(self.field_id), "AdoptionField.field_id")?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "adoption field",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_offset_pair(self.data_offset, self.data_length, "AdoptionField.data")?;
        ensure_limit(LimitKind::DynamicFieldBytes, self.data_length as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrepareReceipt {
    pub plan_digest: Digest128,
    pub fetch_prepared_required_bytes: u32,
    pub adoption_count: u32,
    pub retirement_count: u32,
    pub flags: u32,
    pub expiry_dispatch_serial: u64,
    pub predicted_owner_revision: u64,
}

impl WireRecord for PrepareReceipt {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            plan_digest: Digest128::decode(bytes)?,
            fetch_prepared_required_bytes: read_u32(bytes, 16)?,
            adoption_count: read_u32(bytes, 20)?,
            retirement_count: read_u32(bytes, 24)?,
            flags: read_u32(bytes, 28)?,
            expiry_dispatch_serial: read_u64(bytes, 32)?,
            predicted_owner_revision: read_u64(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.plan_digest.encode(bytes)?;
        write_u32(bytes, 16, self.fetch_prepared_required_bytes)?;
        write_u32(bytes, 20, self.adoption_count)?;
        write_u32(bytes, 24, self.retirement_count)?;
        write_u32(bytes, 28, self.flags)?;
        write_u64(bytes, 32, self.expiry_dispatch_serial)?;
        write_u64(bytes, 40, self.predicted_owner_revision)?;
        Ok(())
    }
}

impl PrepareReceipt {
    fn validate(&self) -> WireResult<()> {
        if self.plan_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "PrepareReceipt.plan_digest",
            });
        }
        ensure_packet_bytes(self.fetch_prepared_required_bytes as usize)?;
        ensure_limit(LimitKind::AdoptedNodes, self.adoption_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.retirement_count as usize,
        )?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PREPARE_RECEIPT_KNOWN_FLAGS),
            "prepare receipt",
        )?;
        if self.flags & PREPARE_RECEIPT_FLAG_CREATED_TABLE != 0
            && self.flags & PREPARE_RECEIPT_FLAG_NO_TABLE != 0
        {
            return Err(WireError::InvalidSemantics(
                "prepare receipt cannot both create and omit a table",
            ));
        }
        if (self.flags & PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS != 0) != (self.retirement_count != 0)
        {
            return Err(WireError::InvalidSemantics(
                "prepare receipt retirement flag does not match its count",
            ));
        }
        validate_nonzero(
            self.expiry_dispatch_serial,
            "PrepareReceipt.expiry_dispatch_serial",
        )?;
        validate_nonzero(
            self.predicted_owner_revision,
            "PrepareReceipt.predicted_owner_revision",
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedPlanHeader {
    pub plan_digest: Digest128,
    pub adoptions_offset: u32,
    pub adoption_count: u32,
    pub retirements_offset: u32,
    pub retirement_count: u32,
}

impl WireRecord for PreparedPlanHeader {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            plan_digest: Digest128::decode(bytes)?,
            adoptions_offset: read_u32(bytes, 16)?,
            adoption_count: read_u32(bytes, 20)?,
            retirements_offset: read_u32(bytes, 24)?,
            retirement_count: read_u32(bytes, 28)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.plan_digest.encode(bytes)?;
        write_u32(bytes, 16, self.adoptions_offset)?;
        write_u32(bytes, 20, self.adoption_count)?;
        write_u32(bytes, 24, self.retirements_offset)?;
        write_u32(bytes, 28, self.retirement_count)?;
        Ok(())
    }
}

impl PreparedPlanHeader {
    fn validate(&self) -> WireResult<()> {
        if self.plan_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "PreparedPlanHeader.plan_digest",
            });
        }
        validate_offset_pair(
            self.adoptions_offset,
            self.adoption_count,
            "PreparedPlanHeader.adoptions",
        )?;
        validate_offset_pair(
            self.retirements_offset,
            self.retirement_count,
            "PreparedPlanHeader.retirements",
        )?;
        ensure_limit(LimitKind::AdoptedNodes, self.adoption_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.retirement_count as usize,
        )?;
        Ok(())
    }
}
