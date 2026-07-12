use acacia_scripting_core::script_packet::wire::{
    Opcode, PacketHeader, PacketStatus, PacketView, WireError, WireRecord, PACKET_ALIGNMENT,
    PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
};

#[derive(Debug)]
pub(super) struct PacketFailure {
    pub(super) status: PacketStatus,
    pub(super) message: String,
}

impl PacketFailure {
    pub(super) fn new(status: PacketStatus, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl From<WireError> for PacketFailure {
    fn from(error: WireError) -> Self {
        let status = match error {
            WireError::BufferTooSmall { .. } => PacketStatus::BufferTooSmall,
            WireError::AbiVersion(_) => PacketStatus::AbiMismatch,
            WireError::Limit(_) => PacketStatus::LimitExceeded,
            _ => PacketStatus::InvalidPacket,
        };
        Self::new(status, error.to_string())
    }
}

pub(super) type PacketResult<T> = Result<T, PacketFailure>;

pub(super) fn decode_request(packet: &[u8]) -> PacketResult<PacketView<'_>> {
    Ok(PacketView::decode_request(packet)?)
}

pub(super) struct ResponseEncoder {
    bytes: Vec<u8>,
    header: PacketHeader,
    top_record_size: usize,
    top_record_count: usize,
    payload_start: usize,
    cursor: usize,
    top_written: Vec<bool>,
    reserved: Vec<ReservedRecords>,
}

struct ReservedRecords {
    offset: u32,
    record_size: usize,
    written: Vec<bool>,
}

impl ResponseEncoder {
    pub(super) fn new<R: WireRecord>(
        request: PacketHeader,
        transaction_id: u64,
        storage_epoch: u64,
        top_record_count: usize,
    ) -> PacketResult<Self> {
        let top_bytes = R::SIZE.checked_mul(top_record_count).ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "record size overflow")
        })?;
        let payload_start =
            align(PACKET_HEADER_BYTES.checked_add(top_bytes).ok_or_else(|| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet size overflow")
            })?)?;
        acacia_scripting_core::script_packet::limits::ensure_packet_bytes(payload_start)
            .map_err(WireError::from)?;
        let mut bytes = vec![0; payload_start];
        let mut header = PacketHeader::request(request.opcode, request.request_id);
        header.flags = PACKET_FLAG_RESPONSE;
        header.transaction_id = transaction_id;
        header.storage_epoch = storage_epoch;
        header.record_count = u32::try_from(top_record_count).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "record count overflow")
        })?;
        header.records_offset = if top_record_count == 0 {
            0
        } else {
            PACKET_HEADER_BYTES as u32
        };
        header.encode(&mut bytes)?;
        Ok(Self {
            bytes,
            header,
            top_record_size: R::SIZE,
            top_record_count,
            payload_start,
            cursor: payload_start,
            top_written: vec![false; top_record_count],
            reserved: Vec::new(),
        })
    }

    pub(super) fn append_bytes(&mut self, value: &[u8]) -> PacketResult<(u32, u32)> {
        if value.is_empty() {
            return Ok((0, 0));
        }
        let offset = align(self.cursor)?;
        if offset > self.bytes.len() {
            self.bytes.resize(offset, 0);
        }
        let end = offset.checked_add(value.len()).ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "packet size overflow")
        })?;
        acacia_scripting_core::script_packet::limits::ensure_packet_bytes(end)
            .map_err(WireError::from)?;
        self.bytes.resize(end, 0);
        self.bytes[offset..end].copy_from_slice(value);
        self.cursor = end;
        Ok((
            u32::try_from(offset).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet offset overflow")
            })?,
            u32::try_from(value.len()).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet length overflow")
            })?,
        ))
    }

    pub(super) fn append_records<R: WireRecord>(
        &mut self,
        records: &[R],
    ) -> PacketResult<(u32, u32)> {
        if records.is_empty() {
            return Ok((0, 0));
        }
        let offset = align(self.cursor)?;
        if offset > self.bytes.len() {
            self.bytes.resize(offset, 0);
        }
        let length = R::SIZE.checked_mul(records.len()).ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "record bytes overflow")
        })?;
        let end = offset.checked_add(length).ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "packet size overflow")
        })?;
        acacia_scripting_core::script_packet::limits::ensure_packet_bytes(end)
            .map_err(WireError::from)?;
        self.bytes.resize(end, 0);
        for (index, record) in records.iter().enumerate() {
            let start = offset + index * R::SIZE;
            record.encode(&mut self.bytes[start..start + R::SIZE])?;
        }
        self.cursor = end;
        Ok((
            u32::try_from(offset).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet offset overflow")
            })?,
            u32::try_from(records.len()).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "record count overflow")
            })?,
        ))
    }

    pub(super) fn reserve_records<R: WireRecord>(
        &mut self,
        count: usize,
    ) -> PacketResult<(u32, u32)> {
        if count == 0 {
            return Ok((0, 0));
        }
        let offset = align(self.cursor)?;
        if offset > self.bytes.len() {
            self.bytes.resize(offset, 0);
        }
        let length = R::SIZE.checked_mul(count).ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "record bytes overflow")
        })?;
        let end = offset.checked_add(length).ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "packet size overflow")
        })?;
        acacia_scripting_core::script_packet::limits::ensure_packet_bytes(end)
            .map_err(WireError::from)?;
        self.bytes.resize(end, 0);
        self.cursor = end;
        self.reserved.push(ReservedRecords {
            offset: u32::try_from(offset).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet offset overflow")
            })?,
            record_size: R::SIZE,
            written: vec![false; count],
        });
        Ok((
            u32::try_from(offset).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet offset overflow")
            })?,
            u32::try_from(count).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "record count overflow")
            })?,
        ))
    }

    pub(super) fn set_reserved_record<R: WireRecord>(
        &mut self,
        offset: u32,
        index: usize,
        record: &R,
    ) -> PacketResult<()> {
        let start = usize::try_from(offset)
            .ok()
            .and_then(|offset| offset.checked_add(index.checked_mul(R::SIZE)?))
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "reserved record offset overflow")
            })?;
        let end = start.checked_add(R::SIZE).ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "reserved record range overflow")
        })?;
        let bytes = self.bytes.get_mut(start..end).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::Internal,
                "reserved record lies outside packet",
            )
        })?;
        record.encode(bytes)?;
        let reservation = self
            .reserved
            .iter_mut()
            .find(|reservation| reservation.offset == offset && reservation.record_size == R::SIZE)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "record range was not reserved")
            })?;
        let written = reservation.written.get_mut(index).ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "reserved record index is invalid")
        })?;
        *written = true;
        Ok(())
    }

    pub(super) fn set_top_record<R: WireRecord>(
        &mut self,
        index: usize,
        record: &R,
    ) -> PacketResult<()> {
        if R::SIZE != self.top_record_size || index >= self.top_record_count {
            return Err(PacketFailure::new(
                PacketStatus::Internal,
                "top-level response record shape mismatch",
            ));
        }
        let start = PACKET_HEADER_BYTES + index * R::SIZE;
        record.encode(&mut self.bytes[start..start + R::SIZE])?;
        self.top_written[index] = true;
        Ok(())
    }

    pub(super) fn header_mut(&mut self) -> &mut PacketHeader {
        &mut self.header
    }

    pub(super) fn finish(mut self) -> PacketResult<Vec<u8>> {
        if self.top_written.iter().any(|written| !written)
            || self
                .reserved
                .iter()
                .any(|reservation| reservation.written.iter().any(|written| !written))
        {
            return Err(PacketFailure::new(
                PacketStatus::Internal,
                "response contains an unwritten reserved record",
            ));
        }
        self.bytes.resize(self.cursor, 0);
        self.header.used_bytes = u32::try_from(self.cursor)
            .map_err(|_| PacketFailure::new(PacketStatus::LimitExceeded, "packet size overflow"))?;
        self.header.required_bytes = self.header.used_bytes;
        if self.cursor > self.payload_start {
            self.header.payload_offset = u32::try_from(self.payload_start).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "packet offset overflow")
            })?;
            self.header.payload_length =
                u32::try_from(self.cursor - self.payload_start).map_err(|_| {
                    PacketFailure::new(PacketStatus::LimitExceeded, "packet length overflow")
                })?;
        }
        self.header.encode(&mut self.bytes)?;
        Ok(self.bytes)
    }
}

pub(super) fn error_response(
    request: PacketHeader,
    status: PacketStatus,
    required_bytes: Option<usize>,
    message: &str,
) -> Vec<u8> {
    let is_buffer = status == PacketStatus::BufferTooSmall;
    let detail = if is_buffer {
        ""
    } else if message.is_empty() {
        "script packet error"
    } else {
        message
    };
    let mut detail_len = detail
        .len()
        .min(acacia_scripting_core::script_packet::limits::MAX_TEXT_BYTES);
    while !detail.is_char_boundary(detail_len) {
        detail_len -= 1;
    }
    let used = if detail_len == 0 {
        PACKET_HEADER_BYTES
    } else {
        PACKET_HEADER_BYTES + detail_len
    };
    let mut bytes = vec![0; used];
    if detail_len != 0 {
        bytes[PACKET_HEADER_BYTES..used].copy_from_slice(&detail.as_bytes()[..detail_len]);
    }
    let mut header = PacketHeader::request(request.opcode, request.request_id);
    header.flags = PACKET_FLAG_RESPONSE;
    if matches!(
        status,
        PacketStatus::RevisionConflict
            | PacketStatus::AccessViolation
            | PacketStatus::Internal
            | PacketStatus::FatalManaged
    ) {
        header.flags |= PACKET_FLAG_FATAL;
    }
    header.status = status;
    header.transaction_id = request.transaction_id;
    header.used_bytes = used as u32;
    header.required_bytes = u32::try_from(required_bytes.unwrap_or(used)).unwrap_or(u32::MAX);
    if detail_len != 0 {
        header.payload_offset = PACKET_HEADER_BYTES as u32;
        header.payload_length = detail_len as u32;
    }
    let _ = header.encode(&mut bytes);
    bytes
}

pub(super) fn validate_top_level<R: WireRecord>(view: &PacketView<'_>) -> PacketResult<Vec<R>> {
    view.validate_top_level::<R>()?;
    let header = view.header();
    Ok(view.records::<R>(
        header.records_offset,
        header.record_count,
        "top-level records",
    )?)
}

fn align(value: usize) -> PacketResult<usize> {
    value
        .checked_add(PACKET_ALIGNMENT - 1)
        .map(|value| value & !(PACKET_ALIGNMENT - 1))
        .ok_or_else(|| PacketFailure::new(PacketStatus::LimitExceeded, "packet alignment overflow"))
}

pub(super) fn opcode_name(opcode: Opcode) -> &'static str {
    match opcode {
        Opcode::Fetch => "FETCH",
        Opcode::PatchNonReference => "PATCH_NON_REFERENCE",
        Opcode::InstallHandles => "INSTALL_HANDLES",
        Opcode::Prepare => "PREPARE",
        Opcode::FetchPrepared => "FETCH_PREPARED",
        Opcode::Commit => "COMMIT",
        Opcode::Abort => "ABORT",
        Opcode::DispatchPhase => "DISPATCH_PHASE",
        Opcode::DispatchControl => "DISPATCH_CONTROL",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_error_message_uses_a_canonical_fallback_detail() {
        let response = error_response(
            PacketHeader::request(Opcode::Fetch, 1),
            PacketStatus::InvalidPacket,
            None,
            "",
        );
        let view = PacketView::decode_response(&response).unwrap();
        let header = view.header();
        assert_eq!(header.payload_offset, PACKET_HEADER_BYTES as u32);
        assert_ne!(header.payload_length, 0);
        assert_eq!(header.required_bytes, header.used_bytes);
        assert_eq!(
            view.utf8(
                header.payload_offset,
                header.payload_length,
                "fallback error detail",
            )
            .unwrap(),
            "script packet error"
        );
    }
}
