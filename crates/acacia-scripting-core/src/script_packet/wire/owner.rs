use super::core::*;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct OwnerKey {
    pub owner_kind: OwnerKind,
    pub entity_bits: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
    pub table_owner_id: u64,
    pub reference_id: u64,
}

impl OwnerKey {
    pub const SIZE: usize = 48;

    pub fn script(
        entity_bits: u64,
        script_type_id: u64,
        layout_id: u64,
        attachment_identity: u64,
    ) -> WireResult<Self> {
        let owner = Self {
            owner_kind: OwnerKind::Script,
            entity_bits,
            concrete_type_id: script_type_id,
            layout_id,
            table_owner_id: attachment_identity,
            reference_id: 0,
        };
        owner.validate()?;
        Ok(owner)
    }

    pub fn reference(
        entity_bits: u64,
        concrete_type_id: u64,
        layout_id: u64,
        table_owner_id: u64,
        reference_id: u64,
    ) -> WireResult<Self> {
        let owner = Self {
            owner_kind: OwnerKind::Reference,
            entity_bits,
            concrete_type_id,
            layout_id,
            table_owner_id,
            reference_id,
        };
        owner.validate()?;
        Ok(owner)
    }

    pub fn validate(&self) -> WireResult<()> {
        if self.entity_bits == 0 {
            return Err(WireError::InvalidOwnerKey("entity bits are zero"));
        }
        if self.concrete_type_id == 0 {
            return Err(WireError::InvalidOwnerKey(
                "concrete/script type ID is zero",
            ));
        }
        if self.layout_id == 0 {
            return Err(WireError::InvalidOwnerKey("layout ID is zero"));
        }
        match self.owner_kind {
            OwnerKind::Script => {
                if self.table_owner_id == 0 {
                    return Err(WireError::InvalidOwnerKey(
                        "script owner attachment identity is zero",
                    ));
                }
                if self.reference_id != 0 {
                    return Err(WireError::InvalidOwnerKey(
                        "script owner has a reference ID",
                    ));
                }
            }
            OwnerKind::Reference => {
                if self.table_owner_id == 0 || self.reference_id == 0 {
                    return Err(WireError::InvalidOwnerKey(
                        "reference owner identity contains zero",
                    ));
                }
            }
        }
        Ok(())
    }
}

impl WireRecord for OwnerKey {
    const SIZE: usize = Self::SIZE;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 4, 4, "OwnerKey.reserved")?;
        let owner = Self {
            owner_kind: OwnerKind::try_from(read_u32(bytes, 0)?)?,
            entity_bits: read_u64(bytes, 8)?,
            concrete_type_id: read_u64(bytes, 16)?,
            layout_id: read_u64(bytes, 24)?,
            table_owner_id: read_u64(bytes, 32)?,
            reference_id: read_u64(bytes, 40)?,
        };
        owner.validate()?;
        Ok(owner)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.owner_kind.into())?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.concrete_type_id)?;
        write_u64(bytes, 24, self.layout_id)?;
        write_u64(bytes, 32, self.table_owner_id)?;
        write_u64(bytes, 40, self.reference_id)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FetchQuery {
    pub owner: OwnerKey,
    pub known_owner_revision: u64,
    pub field_ids_offset: u32,
    pub field_count: u16,
    pub flags: u16,
}

impl WireRecord for FetchQuery {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let field_ids_offset = read_u32(bytes, 56)?;
        let field_count = read_u16(bytes, 60)?;
        validate_offset_pair(
            field_ids_offset,
            u32::from(field_count),
            "FetchQuery.field_ids",
        )?;
        ensure_limit(LimitKind::FetchQueries, usize::from(field_count))?;
        let flags = read_u16(bytes, 62)?;
        validate_known_flags(
            u64::from(flags),
            u64::from(FETCH_KNOWN_FLAGS),
            "fetch query",
        )?;
        Ok(Self {
            owner: OwnerKey::decode(bytes)?,
            known_owner_revision: read_u64(bytes, 48)?,
            field_ids_offset,
            field_count,
            flags,
        })
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        validate_offset_pair(
            self.field_ids_offset,
            u32::from(self.field_count),
            "FetchQuery.field_ids",
        )?;
        ensure_limit(LimitKind::FetchQueries, usize::from(self.field_count))?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(FETCH_KNOWN_FLAGS),
            "fetch query",
        )?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.known_owner_revision)?;
        write_u32(bytes, 56, self.field_ids_offset)?;
        write_u16(bytes, 60, self.field_count)?;
        write_u16(bytes, 62, self.flags)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerSnapshot {
    pub owner: OwnerKey,
    pub owner_revision: u64,
    pub fixed_revision: u64,
    pub graph_revision: u64,
    pub fixed_offset: u32,
    pub fixed_length: u32,
    pub dynamic_records_offset: u32,
    pub dynamic_record_count: u32,
    pub resolved_references_offset: u32,
    pub resolved_reference_count: u32,
    pub canonical_name_offset: u32,
    pub canonical_name_length: u32,
}

impl WireRecord for OwnerSnapshot {
    const SIZE: usize = 104;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            owner_revision: read_u64(bytes, 48)?,
            fixed_revision: read_u64(bytes, 56)?,
            graph_revision: read_u64(bytes, 64)?,
            fixed_offset: read_u32(bytes, 72)?,
            fixed_length: read_u32(bytes, 76)?,
            dynamic_records_offset: read_u32(bytes, 80)?,
            dynamic_record_count: read_u32(bytes, 84)?,
            resolved_references_offset: read_u32(bytes, 88)?,
            resolved_reference_count: read_u32(bytes, 92)?,
            canonical_name_offset: read_u32(bytes, 96)?,
            canonical_name_length: read_u32(bytes, 100)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.owner_revision)?;
        write_u64(bytes, 56, self.fixed_revision)?;
        write_u64(bytes, 64, self.graph_revision)?;
        write_u32(bytes, 72, self.fixed_offset)?;
        write_u32(bytes, 76, self.fixed_length)?;
        write_u32(bytes, 80, self.dynamic_records_offset)?;
        write_u32(bytes, 84, self.dynamic_record_count)?;
        write_u32(bytes, 88, self.resolved_references_offset)?;
        write_u32(bytes, 92, self.resolved_reference_count)?;
        write_u32(bytes, 96, self.canonical_name_offset)?;
        write_u32(bytes, 100, self.canonical_name_length)?;
        Ok(())
    }
}

impl OwnerSnapshot {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(self.owner_revision, "OwnerSnapshot.owner_revision")?;
        validate_nonzero(self.fixed_revision, "OwnerSnapshot.fixed_revision")?;
        validate_nonzero(self.graph_revision, "OwnerSnapshot.graph_revision")?;
        validate_offset_pair(self.fixed_offset, self.fixed_length, "OwnerSnapshot.fixed")?;
        ensure_limit(LimitKind::FixedBlobBytes, self.fixed_length as usize)?;
        validate_offset_pair(
            self.dynamic_records_offset,
            self.dynamic_record_count,
            "OwnerSnapshot.dynamic_records",
        )?;
        validate_offset_pair(
            self.resolved_references_offset,
            self.resolved_reference_count,
            "OwnerSnapshot.resolved_references",
        )?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.resolved_reference_count as usize,
        )?;
        validate_offset_pair(
            self.canonical_name_offset,
            self.canonical_name_length,
            "OwnerSnapshot.canonical_name",
        )?;
        ensure_text_bytes(self.canonical_name_length as usize)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DynamicFieldRecord {
    pub field_id: u32,
    pub encoding: DynamicEncoding,
    pub flags: u16,
    pub field_revision: u64,
    pub data_offset: u32,
    pub data_length: u32,
}

impl WireRecord for DynamicFieldRecord {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            encoding: DynamicEncoding::try_from(read_u16(bytes, 4)?)?,
            flags: read_u16(bytes, 6)?,
            field_revision: read_u64(bytes, 8)?,
            data_offset: read_u32(bytes, 16)?,
            data_length: read_u32(bytes, 20)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u16(bytes, 4, self.encoding.into())?;
        write_u16(bytes, 6, self.flags)?;
        write_u64(bytes, 8, self.field_revision)?;
        write_u32(bytes, 16, self.data_offset)?;
        write_u32(bytes, 20, self.data_length)?;
        Ok(())
    }
}

impl DynamicFieldRecord {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "DynamicFieldRecord.field_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(DYNAMIC_FIELD_KNOWN_FLAGS),
            "dynamic field",
        )?;
        validate_nonzero(self.field_revision, "DynamicFieldRecord.field_revision")?;
        validate_offset_pair(
            self.data_offset,
            self.data_length,
            "DynamicFieldRecord.data",
        )?;
        ensure_limit(LimitKind::DynamicFieldBytes, self.data_length as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedReferenceRecord {
    pub occurrence_id: u32,
    pub field_id: u32,
    pub wire_offset: u32,
    pub role: ReferenceRole,
    pub flags: u16,
    pub reference_id: u64,
    pub table_owner_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
    pub gc_handle: u64,
    pub canonical_name_offset: u32,
    pub canonical_name_length: u32,
}

impl WireRecord for ResolvedReferenceRecord {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            occurrence_id: read_u32(bytes, 0)?,
            field_id: read_u32(bytes, 4)?,
            wire_offset: read_u32(bytes, 8)?,
            role: ReferenceRole::try_from(read_u16(bytes, 12)?)?,
            flags: read_u16(bytes, 14)?,
            reference_id: read_u64(bytes, 16)?,
            table_owner_id: read_u64(bytes, 24)?,
            concrete_type_id: read_u64(bytes, 32)?,
            layout_id: read_u64(bytes, 40)?,
            gc_handle: read_u64(bytes, 48)?,
            canonical_name_offset: read_u32(bytes, 56)?,
            canonical_name_length: read_u32(bytes, 60)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.occurrence_id)?;
        write_u32(bytes, 4, self.field_id)?;
        write_u32(bytes, 8, self.wire_offset)?;
        write_u16(bytes, 12, self.role.into())?;
        write_u16(bytes, 14, self.flags)?;
        write_u64(bytes, 16, self.reference_id)?;
        write_u64(bytes, 24, self.table_owner_id)?;
        write_u64(bytes, 32, self.concrete_type_id)?;
        write_u64(bytes, 40, self.layout_id)?;
        write_u64(bytes, 48, self.gc_handle)?;
        write_u32(bytes, 56, self.canonical_name_offset)?;
        write_u32(bytes, 60, self.canonical_name_length)?;
        Ok(())
    }
}

impl ResolvedReferenceRecord {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.occurrence_id),
            "ResolvedReferenceRecord.occurrence_id",
        )?;
        validate_nonzero(u64::from(self.field_id), "ResolvedReferenceRecord.field_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(RESOLVED_REFERENCE_KNOWN_FLAGS),
            "resolved reference",
        )?;
        validate_offset_pair(
            self.canonical_name_offset,
            self.canonical_name_length,
            "ResolvedReferenceRecord.canonical_name",
        )?;
        ensure_text_bytes(self.canonical_name_length as usize)?;
        if self.flags & RESOLVED_REFERENCE_FLAG_NULL != 0 {
            if self.flags != RESOLVED_REFERENCE_FLAG_NULL
                || self.reference_id != 0
                || self.table_owner_id != 0
                || self.concrete_type_id != 0
                || self.layout_id != 0
                || self.gc_handle != 0
                || self.canonical_name_offset != 0
                || self.canonical_name_length != 0
            {
                return Err(WireError::InvalidOwnerKey(
                    "null resolved reference contains target identity",
                ));
            }
            return Ok(());
        }
        validate_nonzero(self.reference_id, "ResolvedReferenceRecord.reference_id")?;
        validate_nonzero(
            self.table_owner_id,
            "ResolvedReferenceRecord.table_owner_id",
        )?;
        validate_nonzero(
            self.concrete_type_id,
            "ResolvedReferenceRecord.concrete_type_id",
        )?;
        validate_nonzero(self.layout_id, "ResolvedReferenceRecord.layout_id")?;
        if (self.flags & RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT != 0) != (self.gc_handle != 0) {
            return Err(WireError::InvalidOwnerKey(
                "resolved reference handle flag does not match handle",
            ));
        }
        if (self.flags & RESOLVED_REFERENCE_FLAG_NAME_PRESENT != 0)
            != (self.canonical_name_length != 0)
        {
            return Err(WireError::InvalidOwnerKey(
                "resolved reference name flag does not match name",
            ));
        }
        Ok(())
    }
}
