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
        validate_offset_pair(
            self.entries_offset,
            self.entry_count,
            "DispatchPhaseRecord.entries",
        )?;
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
            && entries
                .iter()
                .any(|entry| entry.flags & PHASE_ENTRY_FLAG_START != 0)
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
    /// The script's fixed-field blob, valid while the process-wide blob
    /// generation still equals `fixed_blob.generation`. A zero generation means
    /// the entry carries no blob, and the address and length are zero too.
    pub fixed_blob: DispatchFixedBlob,
}

/// Where one script's fixed-size fields live, and the blob generation that
/// keeps the address valid.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DispatchFixedBlob {
    pub address: u64,
    pub len: u32,
    pub generation: u64,
}

impl WireRecord for DispatchPhaseEntry {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            flags: read_u32(bytes, 24)?,
            fixed_blob: DispatchFixedBlob {
                len: read_u32(bytes, 28)?,
                address: read_u64(bytes, 32)?,
                generation: read_u64(bytes, 40)?,
            },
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
        write_u32(bytes, 28, self.fixed_blob.len)?;
        write_u64(bytes, 32, self.fixed_blob.address)?;
        write_u64(bytes, 40, self.fixed_blob.generation)?;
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
        let blob = self.fixed_blob;
        if blob.generation == 0 && (blob.address != 0 || blob.len != 0) {
            return Err(WireError::InvalidSemantics(
                "dispatch phase entry carries a fixed blob without a generation",
            ));
        }
        if blob.generation != 0 && blob.address == 0 {
            return Err(WireError::ZeroValue {
                field: "DispatchPhaseEntry.fixed_blob.address",
            });
        }
        Ok(())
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
        validate_offset_pair(
            self.entries_offset,
            self.entry_count,
            "DispatchControlRecord.entries",
        )?;
        ensure_limit(LimitKind::PhaseEntries, self.entry_count as usize)?;
        validate_nonzero(
            self.dispatch_serial,
            "DispatchControlRecord.dispatch_serial",
        )?;

        let context_control = self.control == ScriptDispatchControl::EntityDestroyed;
        let empty_control = context_control
            || matches!(
                self.control,
                ScriptDispatchControl::BeginFrame
                    | ScriptDispatchControl::EndFrame
                    | ScriptDispatchControl::PumpEvents
                    | ScriptDispatchControl::InputFixedStep
                    | ScriptDispatchControl::InputProviders
            );
        if empty_control && self.entry_count != 0 {
            return Err(WireError::InvalidSemantics(
                "frame and event-pump controls require an empty entry list",
            ));
        }
        if !empty_control && self.entry_count == 0 {
            return Err(WireError::InvalidSemantics(
                "lifecycle and retirement controls require entries",
            ));
        }
        if self.control == ScriptDispatchControl::RetireReferences || context_control {
            validate_nonzero(
                self.context_entity_bits,
                "DispatchControlRecord.context_entity_bits",
            )?;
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
}

impl WireRecord for DispatchAttachmentEntry {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            attachment_identity: read_u64(bytes, 24)?,
            enabled: bytes[32],
        };
        validate_zero(bytes, 33, 7, "DispatchAttachmentEntry.reserved")?;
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
        Ok(())
    }
}

impl DispatchAttachmentEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchAttachmentEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchAttachmentEntry.entity_bits")?;
        validate_nonzero(
            self.script_type_id,
            "DispatchAttachmentEntry.script_type_id",
        )?;
        validate_nonzero(
            self.attachment_identity,
            "DispatchAttachmentEntry.attachment_identity",
        )?;
        if self.enabled > 1 {
            return Err(WireError::InvalidSemantics(
                "DispatchAttachmentEntry.enabled",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchCollisionEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub other_entity_bits: u64,
    pub contacts_offset: u32,
    pub contacts_count: u32,
    pub impulse0: f32,
    pub impulse1: f32,
    pub kind: u8,
}

impl WireRecord for DispatchCollisionEntry {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 41, 7, "DispatchCollisionEntry.reserved")?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            other_entity_bits: read_u64(bytes, 16)?,
            contacts_offset: read_u32(bytes, 24)?,
            contacts_count: read_u32(bytes, 28)?,
            impulse0: f32::from_bits(read_u32(bytes, 32)?),
            impulse1: f32::from_bits(read_u32(bytes, 36)?),
            kind: bytes[40],
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.other_entity_bits)?;
        write_u32(bytes, 24, self.contacts_offset)?;
        write_u32(bytes, 28, self.contacts_count)?;
        write_u32(bytes, 32, self.impulse0.to_bits())?;
        write_u32(bytes, 36, self.impulse1.to_bits())?;
        bytes[40] = self.kind;
        Ok(())
    }
}

impl DispatchCollisionEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchCollisionEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchCollisionEntry.entity_bits")?;
        validate_nonzero(
            self.other_entity_bits,
            "DispatchCollisionEntry.other_entity_bits",
        )?;
        validate_offset_pair(
            self.contacts_offset,
            self.contacts_count,
            "DispatchCollisionEntry.contacts",
        )?;
        ensure_limit(LimitKind::CollectionElements, self.contacts_count as usize)?;
        validate_finite(self.impulse0, "dispatch collision impulse0 must be finite")?;
        validate_finite(self.impulse1, "dispatch collision impulse1 must be finite")?;
        validate_event_kind(self.kind, "dispatch collision kind")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchTriggerEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub other_entity_bits: u64,
    pub kind: u8,
}

impl WireRecord for DispatchTriggerEntry {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 25, 7, "DispatchTriggerEntry.reserved")?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            other_entity_bits: read_u64(bytes, 16)?,
            kind: bytes[24],
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.other_entity_bits)?;
        bytes[24] = self.kind;
        Ok(())
    }
}

impl DispatchTriggerEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchTriggerEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchTriggerEntry.entity_bits")?;
        validate_nonzero(
            self.other_entity_bits,
            "DispatchTriggerEntry.other_entity_bits",
        )?;
        validate_event_kind(self.kind, "dispatch trigger kind")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchContactPoint3D {
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub normal_z: f32,
    pub penetration: f32,
    pub impulse: f32,
}

impl WireRecord for DispatchContactPoint3D {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            position_x: f32::from_bits(read_u32(bytes, 0)?),
            position_y: f32::from_bits(read_u32(bytes, 4)?),
            position_z: f32::from_bits(read_u32(bytes, 8)?),
            normal_x: f32::from_bits(read_u32(bytes, 12)?),
            normal_y: f32::from_bits(read_u32(bytes, 16)?),
            normal_z: f32::from_bits(read_u32(bytes, 20)?),
            penetration: f32::from_bits(read_u32(bytes, 24)?),
            impulse: f32::from_bits(read_u32(bytes, 28)?),
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.position_x.to_bits())?;
        write_u32(bytes, 4, self.position_y.to_bits())?;
        write_u32(bytes, 8, self.position_z.to_bits())?;
        write_u32(bytes, 12, self.normal_x.to_bits())?;
        write_u32(bytes, 16, self.normal_y.to_bits())?;
        write_u32(bytes, 20, self.normal_z.to_bits())?;
        write_u32(bytes, 24, self.penetration.to_bits())?;
        write_u32(bytes, 28, self.impulse.to_bits())?;
        Ok(())
    }
}

impl DispatchContactPoint3D {
    fn validate(&self) -> WireResult<()> {
        for (value, field) in [
            (self.position_x, "3D contact position_x must be finite"),
            (self.position_y, "3D contact position_y must be finite"),
            (self.position_z, "3D contact position_z must be finite"),
            (self.normal_x, "3D contact normal_x must be finite"),
            (self.normal_y, "3D contact normal_y must be finite"),
            (self.normal_z, "3D contact normal_z must be finite"),
            (self.penetration, "3D contact penetration must be finite"),
            (self.impulse, "3D contact impulse must be finite"),
        ] {
            validate_finite(value, field)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchContactPoint2D {
    pub position_x: f32,
    pub position_y: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub penetration: f32,
    pub impulse: f32,
}

impl WireRecord for DispatchContactPoint2D {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            position_x: f32::from_bits(read_u32(bytes, 0)?),
            position_y: f32::from_bits(read_u32(bytes, 4)?),
            normal_x: f32::from_bits(read_u32(bytes, 8)?),
            normal_y: f32::from_bits(read_u32(bytes, 12)?),
            penetration: f32::from_bits(read_u32(bytes, 16)?),
            impulse: f32::from_bits(read_u32(bytes, 20)?),
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.position_x.to_bits())?;
        write_u32(bytes, 4, self.position_y.to_bits())?;
        write_u32(bytes, 8, self.normal_x.to_bits())?;
        write_u32(bytes, 12, self.normal_y.to_bits())?;
        write_u32(bytes, 16, self.penetration.to_bits())?;
        write_u32(bytes, 20, self.impulse.to_bits())?;
        Ok(())
    }
}

impl DispatchContactPoint2D {
    fn validate(&self) -> WireResult<()> {
        for (value, field) in [
            (self.position_x, "2D contact position_x must be finite"),
            (self.position_y, "2D contact position_y must be finite"),
            (self.normal_x, "2D contact normal_x must be finite"),
            (self.normal_y, "2D contact normal_y must be finite"),
            (self.penetration, "2D contact penetration must be finite"),
            (self.impulse, "2D contact impulse must be finite"),
        ] {
            validate_finite(value, field)?;
        }
        Ok(())
    }
}

fn validate_event_kind(kind: u8, field: &'static str) -> WireResult<()> {
    if kind > 2 {
        return Err(WireError::InvalidEnum {
            field,
            value: u64::from(kind),
        });
    }
    Ok(())
}
