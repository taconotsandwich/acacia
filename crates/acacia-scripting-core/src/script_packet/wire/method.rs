use super::core::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchMethodEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
    pub attachment_identity: u64,
    pub method_id: u64,
    pub arguments_offset: u32,
    pub arguments_length: u32,
}

impl WireRecord for DispatchMethodEntry {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let entry = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            attachment_identity: read_u64(bytes, 24)?,
            method_id: read_u64(bytes, 32)?,
            arguments_offset: read_u32(bytes, 40)?,
            arguments_length: read_u32(bytes, 44)?,
        };
        entry.validate()?;
        Ok(entry)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        write_u64(bytes, 24, self.attachment_identity)?;
        write_u64(bytes, 32, self.method_id)?;
        write_u32(bytes, 40, self.arguments_offset)?;
        write_u32(bytes, 44, self.arguments_length)
    }
}

impl DispatchMethodEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchMethodEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchMethodEntry.entity_bits")?;
        validate_nonzero(self.script_type_id, "DispatchMethodEntry.script_type_id")?;
        validate_nonzero(
            self.attachment_identity,
            "DispatchMethodEntry.attachment_identity",
        )?;
        validate_nonzero(self.method_id, "DispatchMethodEntry.method_id")?;
        validate_offset_pair(
            self.arguments_offset,
            self.arguments_length,
            "DispatchMethodEntry.arguments",
        )
    }
}
