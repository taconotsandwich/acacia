use super::core::*;
use super::protocol::*;

#[derive(Clone, Copy, Debug)]
pub struct PacketView<'a> {
    packet: &'a [u8],
    header: PacketHeader,
}

impl<'a> PacketView<'a> {
    pub fn decode(packet: &'a [u8]) -> WireResult<Self> {
        let header = PacketHeader::decode(packet)?;
        Ok(Self { packet, header })
    }

    pub fn decode_request(packet: &'a [u8]) -> WireResult<Self> {
        let view = Self::decode(packet)?;
        view.validate_direction(PacketDirection::Request)?;
        Ok(view)
    }

    pub fn decode_request_with_records<R: WireRecord>(packet: &'a [u8]) -> WireResult<Self> {
        let view = Self::decode_request(packet)?;
        view.validate_top_level::<R>()?;
        Ok(view)
    }

    pub fn decode_response(packet: &'a [u8]) -> WireResult<Self> {
        let view = Self::decode(packet)?;
        view.validate_direction(PacketDirection::Response)?;
        Ok(view)
    }

    pub const fn header(&self) -> PacketHeader {
        self.header
    }

    pub fn bytes(&self) -> &'a [u8] {
        &self.packet[..self.header.used_bytes as usize]
    }

    pub fn range(&self, range: WireRange) -> WireResult<&'a [u8]> {
        validate_range(
            range.offset,
            range.length,
            self.header.used_bytes,
            range.field,
        )?;
        if range.length == 0 {
            return Ok(&[]);
        }
        let start = range.offset as usize;
        let end = start + range.length as usize;
        Ok(&self.packet[start..end])
    }

    pub fn byte_range(
        &self,
        offset: u32,
        length: u32,
        field: &'static str,
    ) -> WireResult<&'a [u8]> {
        self.range(WireRange::bytes(offset, length, field)?)
    }

    pub fn utf8(&self, offset: u32, length: u32, field: &'static str) -> WireResult<&'a str> {
        ensure_text_bytes(length as usize)?;
        str::from_utf8(self.byte_range(offset, length, field)?).map_err(|_| WireError::InvalidUtf8)
    }

    pub fn records<R: WireRecord>(
        &self,
        offset: u32,
        count: u32,
        field: &'static str,
    ) -> WireResult<Vec<R>> {
        let range = WireRange::records::<R>(offset, count, field)?;
        let bytes = self.range(range)?;
        bytes.chunks_exact(R::SIZE).map(R::decode).collect()
    }

    pub fn validate_canonical_ranges(&self, ranges: &[WireRange]) -> WireResult<()> {
        self.validate_canonical_region(PACKET_HEADER_BYTES as u32, self.header.used_bytes, ranges)
    }

    pub fn validate_canonical_subranges(
        &self,
        container: WireRange,
        ranges: &[WireRange],
    ) -> WireResult<()> {
        self.range(container)?;
        self.validate_canonical_region(
            container.offset,
            container.offset + container.length,
            ranges,
        )
    }

    fn validate_canonical_region(
        &self,
        region_start: u32,
        region_end: u32,
        ranges: &[WireRange],
    ) -> WireResult<()> {
        let mut ranges = ranges
            .iter()
            .copied()
            .filter(|range| range.length != 0)
            .collect::<Vec<_>>();
        ranges.sort_unstable_by_key(|range| range.offset);

        let mut previous_end = region_start;
        for range in ranges {
            validate_range(
                range.offset,
                range.length,
                self.header.used_bytes,
                range.field,
            )?;
            if range.offset < previous_end {
                return Err(WireError::OverlappingRange {
                    previous_end,
                    next_offset: range.offset,
                });
            }
            if range.offset + range.length > region_end {
                return Err(WireError::RangeOutOfBounds {
                    field: range.field,
                    offset: range.offset,
                    length: range.length,
                    used: region_end,
                });
            }
            let expected = u32::try_from(aligned(previous_end as usize)?)
                .map_err(|_| WireError::RangeOverflow { field: range.field })?;
            if range.offset != expected {
                return Err(WireError::NonCanonicalOffset {
                    expected,
                    actual: range.offset,
                });
            }
            for (index, byte) in self.packet[previous_end as usize..range.offset as usize]
                .iter()
                .enumerate()
            {
                if *byte != 0 {
                    return Err(WireError::NonZeroPadding {
                        offset: previous_end + index as u32,
                    });
                }
            }
            previous_end = range.offset + range.length;
        }

        if previous_end != region_end {
            return Err(WireError::TrailingBytes {
                expected_end: previous_end,
                used: region_end,
            });
        }
        Ok(())
    }

    pub fn validate_top_level<R: WireRecord>(&self) -> WireResult<()> {
        let records = WireRange::records::<R>(
            self.header.records_offset,
            self.header.record_count,
            "top-level records",
        )?;
        let payload = WireRange::bytes(
            self.header.payload_offset,
            self.header.payload_length,
            "byte payload",
        )?;
        self.validate_canonical_ranges(&[records, payload])
    }

    pub fn validate_empty_body(&self) -> WireResult<()> {
        if self.header.used_bytes != PACKET_HEADER_BYTES as u32
            || self.header.record_count != 0
            || self.header.records_offset != 0
            || self.header.payload_offset != 0
            || self.header.payload_length != 0
        {
            return Err(WireError::InvalidSemantics(
                "opcode requires an empty packet body",
            ));
        }
        Ok(())
    }

    pub fn validate_direction(&self, direction: PacketDirection) -> WireResult<()> {
        let header = self.header;
        match direction {
            PacketDirection::Request => {
                if header.flags != 0 {
                    return Err(WireError::InvalidSemantics(
                        "request flags must all be zero",
                    ));
                }
                if header.status != PacketStatus::Ok {
                    return Err(WireError::InvalidSemantics("request status must be OK"));
                }
                if header.required_bytes != 0 {
                    return Err(WireError::InvalidSemantics(
                        "request required_bytes must be zero",
                    ));
                }
                let reverse_dispatch = matches!(
                    header.opcode,
                    Opcode::DispatchPhase | Opcode::DispatchControl
                );
                if reverse_dispatch != (header.storage_epoch != 0) {
                    return Err(WireError::InvalidSemantics(
                        "request storage epoch does not match opcode direction",
                    ));
                }
                let transaction_required = matches!(
                    header.opcode,
                    Opcode::FetchPrepared | Opcode::Commit | Opcode::Abort
                );
                if transaction_required != (header.transaction_id != 0) {
                    return Err(WireError::InvalidSemantics(
                        "request transaction ID does not match opcode semantics",
                    ));
                }
            }
            PacketDirection::Response => {
                if header.flags & PACKET_FLAG_RESPONSE == 0 {
                    return Err(WireError::InvalidSemantics("response flag is not present"));
                }
                if header.status != PacketStatus::Ok && header.record_count != 0 {
                    return Err(WireError::InvalidSemantics(
                        "non-OK response contains records",
                    ));
                }

                let unchanged = header.flags & PACKET_FLAG_UNCHANGED != 0;
                let reset = header.flags & PACKET_FLAG_RESET_CACHES != 0;
                let fatal = header.flags & PACKET_FLAG_FATAL != 0;
                if unchanged
                    && (header.opcode != Opcode::Fetch
                        || header.status != PacketStatus::Ok
                        || reset
                        || fatal
                        || header.record_count != 0
                        || header.payload_length != 0
                        || header.used_bytes != PACKET_HEADER_BYTES as u32)
                {
                    return Err(WireError::InvalidSemantics(
                        "UNCHANGED is only valid for an empty successful FETCH response",
                    ));
                }
                if reset && (header.status != PacketStatus::Ok || unchanged || fatal) {
                    return Err(WireError::InvalidSemantics(
                        "RESET_CACHES is only valid on a non-fatal successful response",
                    ));
                }
                let fatal_status = matches!(
                    header.status,
                    PacketStatus::RevisionConflict
                        | PacketStatus::FatalManaged
                        | PacketStatus::AccessViolation
                        | PacketStatus::Internal
                );
                if fatal {
                    if !matches!(
                        header.status,
                        PacketStatus::RevisionConflict
                            | PacketStatus::FatalManaged
                            | PacketStatus::AccessViolation
                            | PacketStatus::Internal
                    ) || header.record_count != 0
                        || header.payload_length == 0
                    {
                        return Err(WireError::InvalidSemantics(
                            "FATAL requires a fatal status, no records, and UTF-8 detail",
                        ));
                    }
                    self.utf8(header.payload_offset, header.payload_length, "fatal detail")?;
                } else if fatal_status {
                    return Err(WireError::InvalidSemantics(
                        "fatal response status is missing the FATAL flag",
                    ));
                }

                if header.status == PacketStatus::BufferTooSmall
                    && (header.used_bytes != PACKET_HEADER_BYTES as u32
                        || header.required_bytes as usize <= self.packet.len()
                        || header.record_count != 0
                        || header.payload_length != 0)
                {
                    return Err(WireError::InvalidSemantics(
                        "BUFFER_TOO_SMALL must contain only a header and an exact larger requirement",
                    ));
                }
                if header.status != PacketStatus::BufferTooSmall
                    && header.required_bytes != header.used_bytes
                {
                    return Err(WireError::InvalidSemantics(
                        "non-BUFFER_TOO_SMALL response required_bytes must equal used_bytes",
                    ));
                }
                if header.status != PacketStatus::Ok
                    && header.status != PacketStatus::BufferTooSmall
                {
                    if header.payload_length == 0 {
                        return Err(WireError::InvalidSemantics(
                            "error response is missing UTF-8 detail",
                        ));
                    } else {
                        let expected_used = (PACKET_HEADER_BYTES as u32)
                            .checked_add(header.payload_length)
                            .ok_or(WireError::RangeOverflow {
                                field: "error detail",
                            })?;
                        if header.payload_offset != PACKET_HEADER_BYTES as u32
                            || header.used_bytes != expected_used
                        {
                            return Err(WireError::InvalidSemantics(
                                "error response detail must canonically follow the header",
                            ));
                        }
                        self.utf8(header.payload_offset, header.payload_length, "error detail")?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub struct PacketBuilder<'a> {
    packet: &'a mut [u8],
    header: PacketHeader,
    cursor: usize,
    ranges: Vec<WireRange>,
}

impl<'a> PacketBuilder<'a> {
    pub fn new(packet: &'a mut [u8], opcode: Opcode, request_id: u64) -> WireResult<Self> {
        ensure_packet_bytes(packet.len())?;
        if packet.len() < PACKET_HEADER_BYTES {
            return Err(WireError::BufferTooSmall {
                required: PACKET_HEADER_BYTES,
                capacity: packet.len(),
            });
        }
        packet.fill(0);
        Ok(Self {
            packet,
            header: PacketHeader::request(opcode, request_id),
            cursor: PACKET_HEADER_BYTES,
            ranges: Vec::new(),
        })
    }

    pub const fn header(&self) -> PacketHeader {
        self.header
    }

    pub fn header_mut(&mut self) -> &mut PacketHeader {
        &mut self.header
    }

    pub fn append_bytes(&mut self, bytes: &[u8], field: &'static str) -> WireResult<WireRange> {
        if bytes.is_empty() {
            return WireRange::bytes(0, 0, field);
        }
        let offset = aligned(self.cursor)?;
        let end = offset
            .checked_add(bytes.len())
            .ok_or(WireError::RangeOverflow { field })?;
        ensure_packet_bytes(end)?;
        if end > self.packet.len() {
            return Err(WireError::BufferTooSmall {
                required: end,
                capacity: self.packet.len(),
            });
        }
        self.packet[offset..end].copy_from_slice(bytes);
        self.cursor = end;
        let range = WireRange::bytes(
            u32::try_from(offset).map_err(|_| WireError::RangeOverflow { field })?,
            u32::try_from(bytes.len()).map_err(|_| WireError::RangeOverflow { field })?,
            field,
        )?;
        self.ranges.push(range);
        Ok(range)
    }

    pub fn append_records<R: WireRecord>(
        &mut self,
        records: &[R],
        field: &'static str,
    ) -> WireResult<WireRange> {
        if records.is_empty() {
            return WireRange::records::<R>(0, 0, field);
        }
        let offset = aligned(self.cursor)?;
        let length = records
            .len()
            .checked_mul(R::SIZE)
            .ok_or(WireError::RangeOverflow { field })?;
        let end = offset
            .checked_add(length)
            .ok_or(WireError::RangeOverflow { field })?;
        ensure_packet_bytes(end)?;
        if end > self.packet.len() {
            return Err(WireError::BufferTooSmall {
                required: end,
                capacity: self.packet.len(),
            });
        }
        for (index, record) in records.iter().enumerate() {
            let start = offset + index * R::SIZE;
            record.encode(&mut self.packet[start..start + R::SIZE])?;
        }
        self.cursor = end;
        let range = WireRange::records::<R>(
            u32::try_from(offset).map_err(|_| WireError::RangeOverflow { field })?,
            u32::try_from(records.len()).map_err(|_| WireError::RangeOverflow { field })?,
            field,
        )?;
        self.ranges.push(range);
        Ok(range)
    }

    pub fn set_top_level_records(&mut self, range: WireRange, count: u32) -> WireResult<()> {
        validate_offset_pair(range.offset, count, "top-level records")?;
        self.header.records_offset = range.offset;
        self.header.record_count = count;
        Ok(())
    }

    pub fn set_byte_payload(&mut self, range: WireRange) {
        self.header.payload_offset = range.offset;
        self.header.payload_length = range.length;
    }

    pub fn finish(mut self) -> WireResult<usize> {
        self.header.used_bytes =
            u32::try_from(self.cursor).map_err(|_| WireError::RangeOverflow { field: "packet" })?;
        if self.header.flags & PACKET_FLAG_RESPONSE != 0
            && self.header.status != PacketStatus::BufferTooSmall
        {
            self.header.required_bytes = self.header.used_bytes;
        }
        self.header.encode(self.packet)?;
        let view = PacketView::decode(self.packet)?;
        view.validate_canonical_ranges(&self.ranges)?;
        Ok(self.cursor)
    }
}
