use super::core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchPhaseRecord {
    pub phase: ScriptDispatchPhase,
    pub flags: u32,
    pub entries_offset: u32,
    pub entry_count: u32,
    pub dispatch_serial: u64,
    pub delta_seconds: f32,
}

impl WireRecord for DispatchPhaseRecord {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 2, 2, "DispatchPhaseRecord.reserved0")?;
        validate_zero(bytes, 28, 4, "DispatchPhaseRecord.reserved1")?;
        let result = Self {
            phase: ScriptDispatchPhase::try_from(read_u16(bytes, 0)?)?,
            flags: read_u32(bytes, 4)?,
            entries_offset: read_u32(bytes, 8)?,
            entry_count: read_u32(bytes, 12)?,
            dispatch_serial: read_u64(bytes, 16)?,
            delta_seconds: f32::from_bits(read_u32(bytes, 24)?),
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u16(bytes, 0, self.phase.into())?;
        write_u32(bytes, 4, self.flags)?;
        write_u32(bytes, 8, self.entries_offset)?;
        write_u32(bytes, 12, self.entry_count)?;
        write_u64(bytes, 16, self.dispatch_serial)?;
        write_u32(bytes, 24, self.delta_seconds.to_bits())?;
        Ok(())
    }
}

impl DispatchPhaseRecord {
    fn validate(&self) -> WireResult<()> {
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "dispatch phase",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_offset_pair(self.entries_offset, self.entry_count, "DispatchPhaseRecord.entries")?;
        ensure_limit(LimitKind::PhaseEntries, self.entry_count as usize)?;
        validate_nonzero(self.dispatch_serial, "DispatchPhaseRecord.dispatch_serial")?;
        if !self.delta_seconds.is_finite() || self.delta_seconds < 0.0 {
            return Err(WireError::InvalidSemantics(
                "dispatch phase delta seconds must be finite and nonnegative",
            ));
        }
        Ok(())
    }

    pub fn validate_entries(&self, entries: &[DispatchPhaseEntry]) -> WireResult<()> {
        if entries.len() != self.entry_count as usize {
            return Err(WireError::InvalidSemantics(
                "dispatch phase entry count does not match the record",
            ));
        }
        if self.phase != ScriptDispatchPhase::Update
            && entries.iter().any(|entry| entry.flags & PHASE_ENTRY_FLAG_START != 0)
        {
            return Err(WireError::InvalidSemantics(
                "START is only valid in the Update dispatch phase",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchPhaseEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
    pub flags: u32,
    /// Arena slot coordinates holding this script's fixed-size fields. A zero
    /// generation carries no slot.
    pub fixed_blob: DispatchFixedBlob,
}

/// Slot coordinates inside the native fixed-field arena for one attachment.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DispatchFixedBlob {
    pub page: u16,
    pub word_offset: u16,
    pub len: u32,
    pub generation: u32,
}

impl DispatchFixedBlob {
    fn decode_at(bytes: &[u8], offset: usize) -> WireResult<Self> {
        Ok(Self {
            len: read_u32(bytes, offset)?,
            page: read_u16(bytes, offset + 4)?,
            word_offset: read_u16(bytes, offset + 6)?,
            generation: read_u32(bytes, offset + 8)?,
        })
    }

    fn encode_at(self, bytes: &mut [u8], offset: usize) -> WireResult<()> {
        write_u32(bytes, offset, self.len)?;
        write_u16(bytes, offset + 4, self.page)?;
        write_u16(bytes, offset + 6, self.word_offset)?;
        write_u32(bytes, offset + 8, self.generation)?;
        Ok(())
    }

    fn validate(self, zero_message: &'static str, bounds_message: &'static str) -> WireResult<()> {
        if self.generation == 0 {
            if self.page != 0 || self.word_offset != 0 || self.len != 0 {
                return Err(WireError::InvalidSemantics(zero_message));
            }
            return Ok(());
        }
        let len = self.len as usize;
        let payload_words = len.div_ceil(FIXED_ARENA_WORD_BYTES);
        let Some(end_bytes) = usize::from(self.word_offset)
            .checked_add(1 + payload_words)
            .and_then(|words| words.checked_mul(FIXED_ARENA_WORD_BYTES))
        else {
            return Err(WireError::InvalidSemantics(bounds_message));
        };
        if usize::from(self.page) >= FIXED_ARENA_MAX_PAGES
            || len > MAX_FIXED_BLOB_BYTES
            || end_bytes > FIXED_ARENA_PAGE_BYTES
        {
            return Err(WireError::InvalidSemantics(bounds_message));
        }
        Ok(())
    }
}

impl WireRecord for DispatchPhaseEntry {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            flags: read_u32(bytes, 24)?,
            fixed_blob: DispatchFixedBlob::decode_at(bytes, 28)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        write_u32(bytes, 24, self.flags)?;
        self.fixed_blob.encode_at(bytes, 28)?;
        Ok(())
    }
}

impl DispatchPhaseEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchPhaseEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchPhaseEntry.entity_bits")?;
        validate_nonzero(self.script_type_id, "DispatchPhaseEntry.script_type_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PHASE_ENTRY_KNOWN_FLAGS),
            "dispatch phase entry",
        )?;
        if self.flags == 0 {
            return Err(WireError::ZeroValue {
                field: "DispatchPhaseEntry.flags",
            });
        }
        self.fixed_blob.validate(
            "dispatch phase entry carries a fixed blob without a generation",
            "dispatch phase entry fixed blob exceeds arena bounds",
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchControlRecord {
    pub control: ScriptDispatchControl,
    pub flags: u32,
    pub entries_offset: u32,
    pub entry_count: u32,
    pub dispatch_serial: u64,
    pub context_entity_bits: u64,
}

impl WireRecord for DispatchControlRecord {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 2, 2, "DispatchControlRecord.reserved")?;
        let result = Self {
            control: ScriptDispatchControl::try_from(read_u16(bytes, 0)?)?,
            flags: read_u32(bytes, 4)?,
            entries_offset: read_u32(bytes, 8)?,
            entry_count: read_u32(bytes, 12)?,
            dispatch_serial: read_u64(bytes, 16)?,
            context_entity_bits: read_u64(bytes, 24)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u16(bytes, 0, self.control.into())?;
        write_u32(bytes, 4, self.flags)?;
        write_u32(bytes, 8, self.entries_offset)?;
        write_u32(bytes, 12, self.entry_count)?;
        write_u64(bytes, 16, self.dispatch_serial)?;
        write_u64(bytes, 24, self.context_entity_bits)?;
        Ok(())
    }
}

impl DispatchControlRecord {
    fn validate(&self) -> WireResult<()> {
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "dispatch control",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_offset_pair(self.entries_offset, self.entry_count, "DispatchControlRecord.entries")?;
        ensure_limit(LimitKind::PhaseEntries, self.entry_count as usize)?;
        validate_nonzero(self.dispatch_serial, "DispatchControlRecord.dispatch_serial")?;

        let context_control = self.control == ScriptDispatchControl::EntityDestroyed;
        let empty_control = context_control
            || matches!(
                self.control,
                ScriptDispatchControl::BeginFrame
                    | ScriptDispatchControl::EndFrame
                    | ScriptDispatchControl::PumpEvents
                    | ScriptDispatchControl::InputFixedStep
                    | ScriptDispatchControl::InputProviders
                    | ScriptDispatchControl::FixedUpdateWaits
                    | ScriptDispatchControl::EndOfFrameWaits
            );
        if empty_control && self.entry_count != 0 {
            return Err(WireError::InvalidSemantics(
                "frame and event-pump controls require an empty entry list",
            ));
        }
        if self.control == ScriptDispatchControl::DispatchUIEvent && self.entry_count != 1 {
            return Err(WireError::InvalidSemantics("UI dispatch carries one payload"));
        }
        if !empty_control && self.entry_count == 0 {
            return Err(WireError::InvalidSemantics(
                "lifecycle and retirement controls require entries",
            ));
        }
        if self.control == ScriptDispatchControl::RetireReferences || context_control {
            validate_nonzero(self.context_entity_bits, "DispatchControlRecord.context_entity_bits")?;
        } else if self.context_entity_bits != 0 {
            return Err(WireError::NonZeroReserved {
                field: "DispatchControlRecord.context_entity_bits",
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchLifecycleEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
}

impl WireRecord for DispatchLifecycleEntry {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        Ok(())
    }
}

impl DispatchLifecycleEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchLifecycleEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchLifecycleEntry.entity_bits")?;
        validate_nonzero(self.script_type_id, "DispatchLifecycleEntry.script_type_id")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchAttachmentEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
    pub attachment_identity: u64,
    pub enabled: u8,
    pub fixed_blob: DispatchFixedBlob,
}

impl WireRecord for DispatchAttachmentEntry {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 33, 3, "DispatchAttachmentEntry.reserved")?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            attachment_identity: read_u64(bytes, 24)?,
            enabled: bytes[32],
            fixed_blob: DispatchFixedBlob::decode_at(bytes, 36)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        write_u64(bytes, 24, self.attachment_identity)?;
        bytes[32] = self.enabled;
        self.fixed_blob.encode_at(bytes, 36)?;
        Ok(())
    }
}

impl DispatchAttachmentEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchAttachmentEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchAttachmentEntry.entity_bits")?;
        validate_nonzero(self.script_type_id, "DispatchAttachmentEntry.script_type_id")?;
        validate_nonzero(self.attachment_identity, "DispatchAttachmentEntry.attachment_identity")?;
        if self.enabled > 1 {
            return Err(WireError::InvalidSemantics("DispatchAttachmentEntry.enabled"));
        }
        self.fixed_blob.validate(
            "dispatch attachment entry carries a fixed blob without a generation",
            "dispatch attachment entry fixed blob exceeds arena bounds",
        )
    }
}
