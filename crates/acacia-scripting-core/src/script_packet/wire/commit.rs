use super::core::*;
use super::protocol::Digest128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptionIdentity {
    pub local_reference_id: u32,
    pub table_owner_id: u64,
    pub final_reference_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
}

impl WireRecord for AdoptionIdentity {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 4, 4, "AdoptionIdentity.reserved")?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            table_owner_id: read_u64(bytes, 8)?,
            final_reference_id: read_u64(bytes, 16)?,
            concrete_type_id: read_u64(bytes, 24)?,
            layout_id: read_u64(bytes, 32)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u64(bytes, 8, self.table_owner_id)?;
        write_u64(bytes, 16, self.final_reference_id)?;
        write_u64(bytes, 24, self.concrete_type_id)?;
        write_u64(bytes, 32, self.layout_id)?;
        Ok(())
    }
}

impl AdoptionIdentity {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "AdoptionIdentity.local_reference_id",
        )?;
        validate_nonzero(self.table_owner_id, "AdoptionIdentity.table_owner_id")?;
        validate_nonzero(
            self.final_reference_id,
            "AdoptionIdentity.final_reference_id",
        )?;
        validate_nonzero(self.concrete_type_id, "AdoptionIdentity.concrete_type_id")?;
        validate_nonzero(self.layout_id, "AdoptionIdentity.layout_id")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetirementIdentity {
    pub table_owner_id: u64,
    pub reference_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
    pub gc_handle: u64,
    pub reason: u32,
}

impl WireRecord for RetirementIdentity {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 44, 4, "RetirementIdentity.reserved")?;
        let result = Self {
            table_owner_id: read_u64(bytes, 0)?,
            reference_id: read_u64(bytes, 8)?,
            concrete_type_id: read_u64(bytes, 16)?,
            layout_id: read_u64(bytes, 24)?,
            gc_handle: read_u64(bytes, 32)?,
            reason: read_u32(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.table_owner_id)?;
        write_u64(bytes, 8, self.reference_id)?;
        write_u64(bytes, 16, self.concrete_type_id)?;
        write_u64(bytes, 24, self.layout_id)?;
        write_u64(bytes, 32, self.gc_handle)?;
        write_u32(bytes, 40, self.reason)?;
        Ok(())
    }
}

impl RetirementIdentity {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.table_owner_id, "RetirementIdentity.table_owner_id")?;
        validate_nonzero(self.reference_id, "RetirementIdentity.reference_id")?;
        validate_nonzero(self.concrete_type_id, "RetirementIdentity.concrete_type_id")?;
        validate_nonzero(self.layout_id, "RetirementIdentity.layout_id")?;
        validate_nonzero(self.gc_handle, "RetirementIdentity.gc_handle")?;
        if self.reason > 4 {
            return Err(WireError::InvalidEnum {
                field: "retirement reason",
                value: u64::from(self.reason),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommitBody {
    pub plan_digest: Digest128,
    pub retirement_ack_digest: Digest128,
    pub handles_offset: u32,
    pub handle_count: u32,
    pub validated_retirement_count: u32,
    pub flags: u32,
}

impl WireRecord for CommitBody {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            plan_digest: Digest128::decode(bytes)?,
            retirement_ack_digest: Digest128::decode(&bytes[16..])?,
            handles_offset: read_u32(bytes, 32)?,
            handle_count: read_u32(bytes, 36)?,
            validated_retirement_count: read_u32(bytes, 40)?,
            flags: read_u32(bytes, 44)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.plan_digest.encode(bytes)?;
        self.retirement_ack_digest.encode(&mut bytes[16..])?;
        write_u32(bytes, 32, self.handles_offset)?;
        write_u32(bytes, 36, self.handle_count)?;
        write_u32(bytes, 40, self.validated_retirement_count)?;
        write_u32(bytes, 44, self.flags)?;
        Ok(())
    }
}

impl CommitBody {
    fn validate(&self) -> WireResult<()> {
        if self.plan_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "CommitBody.plan_digest",
            });
        }
        if self.retirement_ack_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "CommitBody.retirement_ack_digest",
            });
        }
        validate_offset_pair(self.handles_offset, self.handle_count, "CommitBody.handles")?;
        ensure_limit(LimitKind::AdoptedNodes, self.handle_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.validated_retirement_count as usize,
        )?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "commit body",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommitHandleRecord {
    pub local_reference_id: u32,
    pub flags: u32,
    pub gc_handle: u64,
    pub table_owner_id: u64,
    pub final_reference_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
}

impl WireRecord for CommitHandleRecord {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            flags: read_u32(bytes, 4)?,
            gc_handle: read_u64(bytes, 8)?,
            table_owner_id: read_u64(bytes, 16)?,
            final_reference_id: read_u64(bytes, 24)?,
            concrete_type_id: read_u64(bytes, 32)?,
            layout_id: read_u64(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u32(bytes, 4, self.flags)?;
        write_u64(bytes, 8, self.gc_handle)?;
        write_u64(bytes, 16, self.table_owner_id)?;
        write_u64(bytes, 24, self.final_reference_id)?;
        write_u64(bytes, 32, self.concrete_type_id)?;
        write_u64(bytes, 40, self.layout_id)?;
        Ok(())
    }
}

impl CommitHandleRecord {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "CommitHandleRecord.local_reference_id",
        )?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "commit handle",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_nonzero(self.gc_handle, "CommitHandleRecord.gc_handle")?;
        validate_nonzero(self.table_owner_id, "CommitHandleRecord.table_owner_id")?;
        validate_nonzero(
            self.final_reference_id,
            "CommitHandleRecord.final_reference_id",
        )?;
        validate_nonzero(self.concrete_type_id, "CommitHandleRecord.concrete_type_id")?;
        validate_nonzero(self.layout_id, "CommitHandleRecord.layout_id")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommitReceipt {
    pub owner_revision: u64,
    pub fixed_revision: u64,
    pub graph_revision: u64,
    pub table_owner_id: u64,
    pub adopted_count: u32,
    pub retired_count: u32,
    pub terminal_digest: u64,
}

impl WireRecord for CommitReceipt {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner_revision: read_u64(bytes, 0)?,
            fixed_revision: read_u64(bytes, 8)?,
            graph_revision: read_u64(bytes, 16)?,
            table_owner_id: read_u64(bytes, 24)?,
            adopted_count: read_u32(bytes, 32)?,
            retired_count: read_u32(bytes, 36)?,
            terminal_digest: read_u64(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.owner_revision)?;
        write_u64(bytes, 8, self.fixed_revision)?;
        write_u64(bytes, 16, self.graph_revision)?;
        write_u64(bytes, 24, self.table_owner_id)?;
        write_u32(bytes, 32, self.adopted_count)?;
        write_u32(bytes, 36, self.retired_count)?;
        write_u64(bytes, 40, self.terminal_digest)?;
        Ok(())
    }
}

impl CommitReceipt {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.owner_revision, "CommitReceipt.owner_revision")?;
        validate_nonzero(self.fixed_revision, "CommitReceipt.fixed_revision")?;
        validate_nonzero(self.graph_revision, "CommitReceipt.graph_revision")?;
        if self.adopted_count != 0 || self.retired_count != 0 {
            validate_nonzero(self.table_owner_id, "CommitReceipt.table_owner_id")?;
        }
        ensure_limit(LimitKind::AdoptedNodes, self.adopted_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.retired_count as usize,
        )?;
        validate_nonzero(self.terminal_digest, "CommitReceipt.terminal_digest")?;
        Ok(())
    }
}
