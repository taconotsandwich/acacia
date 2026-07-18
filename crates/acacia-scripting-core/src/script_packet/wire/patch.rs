use super::core::*;
use super::owner::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PatchOwnerRecord {
    pub owner: OwnerKey,
    pub expected_owner_revision: u64,
    pub patches_offset: u32,
    pub patch_count: u32,
}

impl WireRecord for PatchOwnerRecord {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            expected_owner_revision: read_u64(bytes, 48)?,
            patches_offset: read_u32(bytes, 56)?,
            patch_count: read_u32(bytes, 60)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.expected_owner_revision)?;
        write_u32(bytes, 56, self.patches_offset)?;
        write_u32(bytes, 60, self.patch_count)?;
        Ok(())
    }
}

impl PatchOwnerRecord {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(
            self.expected_owner_revision,
            "PatchOwnerRecord.expected_owner_revision",
        )?;
        validate_offset_pair(
            self.patches_offset,
            self.patch_count,
            "PatchOwnerRecord.patches",
        )?;
        ensure_limit(LimitKind::MutationPatches, self.patch_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NonReferencePatch {
    pub field_id: u32,
    pub flags: u32,
    pub expected_field_revision: u64,
    pub value_offset: u32,
    pub value_length: u32,
}

impl WireRecord for NonReferencePatch {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 24, 8, "NonReferencePatch.reserved")?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            flags: read_u32(bytes, 4)?,
            expected_field_revision: read_u64(bytes, 8)?,
            value_offset: read_u32(bytes, 16)?,
            value_length: read_u32(bytes, 20)?,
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
        write_u32(bytes, 16, self.value_offset)?;
        write_u32(bytes, 20, self.value_length)?;
        Ok(())
    }
}

impl NonReferencePatch {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "NonReferencePatch.field_id")?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "non-reference patch",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_nonzero(
            self.expected_field_revision,
            "NonReferencePatch.expected_field_revision",
        )?;
        validate_offset_pair(
            self.value_offset,
            self.value_length,
            "NonReferencePatch.value",
        )?;
        ensure_limit(LimitKind::DynamicFieldBytes, self.value_length as usize)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PatchResult {
    pub field_id: u32,
    pub field_revision: u64,
}

impl WireRecord for PatchResult {
    const SIZE: usize = 16;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 4, 4, "PatchResult.reserved")?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            field_revision: read_u64(bytes, 8)?,
        };
        validate_nonzero(u64::from(result.field_id), "PatchResult.field_id")?;
        validate_nonzero(result.field_revision, "PatchResult.field_revision")?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "PatchResult.field_id")?;
        validate_nonzero(self.field_revision, "PatchResult.field_revision")?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u64(bytes, 8, self.field_revision)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerRevisionRecord {
    pub owner: OwnerKey,
    pub owner_revision: u64,
    pub fixed_revision: u64,
    pub graph_revision: u64,
    pub patch_results_offset: u32,
    pub patch_result_count: u32,
}

impl WireRecord for OwnerRevisionRecord {
    const SIZE: usize = 80;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            owner_revision: read_u64(bytes, 48)?,
            fixed_revision: read_u64(bytes, 56)?,
            graph_revision: read_u64(bytes, 64)?,
            patch_results_offset: read_u32(bytes, 72)?,
            patch_result_count: read_u32(bytes, 76)?,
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
        write_u32(bytes, 72, self.patch_results_offset)?;
        write_u32(bytes, 76, self.patch_result_count)?;
        Ok(())
    }
}

impl OwnerRevisionRecord {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(self.owner_revision, "OwnerRevisionRecord.owner_revision")?;
        validate_nonzero(self.fixed_revision, "OwnerRevisionRecord.fixed_revision")?;
        validate_nonzero(self.graph_revision, "OwnerRevisionRecord.graph_revision")?;
        validate_offset_pair(
            self.patch_results_offset,
            self.patch_result_count,
            "OwnerRevisionRecord.patch_results",
        )?;
        ensure_limit(LimitKind::MutationPatches, self.patch_result_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstallHandleRecord {
    pub owner: OwnerKey,
    pub expected_graph_revision: u64,
    pub candidate_gc_handle: u64,
}

impl WireRecord for InstallHandleRecord {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            expected_graph_revision: read_u64(bytes, 48)?,
            candidate_gc_handle: read_u64(bytes, 56)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.expected_graph_revision)?;
        write_u64(bytes, 56, self.candidate_gc_handle)?;
        Ok(())
    }
}

impl InstallHandleRecord {
    fn validate(&self) -> WireResult<()> {
        if self.owner.owner_kind != OwnerKind::Reference {
            return Err(WireError::InvalidOwnerKey(
                "handle installation requires a reference owner",
            ));
        }
        self.owner.validate()?;
        validate_nonzero(
            self.expected_graph_revision,
            "InstallHandleRecord.expected_graph_revision",
        )?;
        validate_nonzero(
            self.candidate_gc_handle,
            "InstallHandleRecord.candidate_gc_handle",
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstallHandleResult {
    pub winner_gc_handle: u64,
    pub graph_revision: u64,
    pub flags: u32,
}

impl WireRecord for InstallHandleResult {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            winner_gc_handle: read_u64(bytes, 0)?,
            graph_revision: read_u64(bytes, 8)?,
            flags: read_u32(bytes, 16)?,
        };
        validate_zero(bytes, 20, 4, "InstallHandleResult.reserved")?;
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.winner_gc_handle)?;
        write_u64(bytes, 8, self.graph_revision)?;
        write_u32(bytes, 16, self.flags)?;
        Ok(())
    }
}

impl InstallHandleResult {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            self.winner_gc_handle,
            "InstallHandleResult.winner_gc_handle",
        )?;
        validate_nonzero(self.graph_revision, "InstallHandleResult.graph_revision")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(INSTALL_HANDLE_RESULT_KNOWN_FLAGS),
            "install handle result",
        )?;
        if self.flags.count_ones() != 1 {
            return Err(WireError::UnknownFlags {
                field: "install handle result outcome",
                flags: u64::from(self.flags),
                known: u64::from(INSTALL_HANDLE_RESULT_KNOWN_FLAGS),
            });
        }
        Ok(())
    }
}
