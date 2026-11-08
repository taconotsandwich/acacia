use crate::dispatch::ManagedScriptDispatchPacketFn;
use crate::managed_packet_identity::{next_managed_dispatch_serial, next_managed_request_id};
use crate::script_packet::{
    DispatchPhaseEntry, DispatchPhaseRecord, MAX_PACKET_BYTES, MAX_PHASE_ENTRIES, MAX_TEXT_BYTES,
    Opcode, PACKET_HEADER_BYTES, PacketBuilder, PacketStatus, PacketView, ScriptDispatchPhase,
    WireRange, WireRecord,
};

const MIN_PACKET_CAPACITY: usize = PACKET_HEADER_BYTES + MAX_TEXT_BYTES;

#[derive(Debug, Eq, PartialEq)]
pub struct ManagedPhaseDispatchError(String);

impl std::fmt::Display for ManagedPhaseDispatchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for ManagedPhaseDispatchError {}

#[derive(Default)]
pub struct ManagedPhasePacket {
    packet: Vec<u8>,
    crossing_count: u64,
    crossing_bytes: u64,
}

impl ManagedPhasePacket {
    pub fn crossing_count(&self) -> u64 {
        self.crossing_count
    }

    pub fn crossing_bytes(&self) -> u64 {
        self.crossing_bytes
    }

    pub fn dispatch(
        &mut self,
        callback: ManagedScriptDispatchPacketFn,
        storage_epoch: u64,
        phase: ScriptDispatchPhase,
        delta_seconds: f32,
        entries: &[DispatchPhaseEntry],
    ) -> Result<(), ManagedPhaseDispatchError> {
        assert_ne!(storage_epoch, 0, "managed dispatch storage epoch is zero");
        assert!(entries.len() <= MAX_PHASE_ENTRIES);
        let used_bytes = align8(
            PACKET_HEADER_BYTES
                .checked_add(DispatchPhaseRecord::SIZE)
                .expect("phase packet size overflow"),
        )
        .checked_add(
            entries
                .len()
                .checked_mul(DispatchPhaseEntry::SIZE)
                .expect("phase entry bytes overflow"),
        )
        .expect("phase packet size overflow");
        let capacity = used_bytes.max(MIN_PACKET_CAPACITY);
        assert!(capacity <= MAX_PACKET_BYTES);
        self.packet.resize(capacity, 0);

        let request_id = next_managed_request_id();
        let dispatch_serial = next_managed_dispatch_serial();
        let entries_offset = if entries.is_empty() {
            0
        } else {
            align8(PACKET_HEADER_BYTES + DispatchPhaseRecord::SIZE) as u32
        };
        let phase_record = DispatchPhaseRecord {
            phase,
            flags: 0,
            entries_offset,
            entry_count: u32::try_from(entries.len()).expect("phase entry count exceeds u32"),
            dispatch_serial,
            delta_seconds,
        };
        phase_record
            .validate_entries(entries)
            .expect("native constructed an invalid declared phase");
        let request_header = {
            let mut builder =
                PacketBuilder::new(&mut self.packet, Opcode::DispatchPhase, request_id)
                    .expect("failed to allocate declared phase packet");
            let top = builder
                .append_records(&[phase_record], "declared phase")
                .expect("failed to encode declared phase");
            builder
                .set_top_level_records(top, 1)
                .expect("failed to set declared phase record");
            let encoded_entries = builder
                .append_records(entries, "declared phase entries")
                .expect("failed to encode declared phase entries");
            assert_eq!(encoded_entries.offset(), entries_offset);
            if !entries.is_empty() {
                builder.set_byte_payload(
                    WireRange::bytes(
                        entries_offset,
                        u32::try_from(entries.len() * DispatchPhaseEntry::SIZE)
                            .expect("phase entry bytes exceed u32"),
                        "declared phase tail",
                    )
                    .expect("invalid declared phase tail"),
                );
            }
            builder.header_mut().storage_epoch = storage_epoch;
            let used = builder
                .finish()
                .expect("failed to finish declared phase packet");
            assert_eq!(used, used_bytes);
            PacketView::decode_request(&self.packet)
                .expect("declared phase request is invalid")
                .header()
        };

        self.crossing_count = self
            .crossing_count
            .checked_add(1)
            .expect("managed dispatch crossing count overflow");
        self.crossing_bytes = self
            .crossing_bytes
            .checked_add(self.packet.len() as u64)
            .expect("managed dispatch byte count overflow");
        let fatal_scope = crate::script_fatal::DispatchFatalScope::enter();
        // SAFETY: The callback contract is one bounded request packet plus its full writable
        // capacity. `self.packet` was resized to `capacity`, which is asserted at most
        // `MAX_PACKET_BYTES` (16 MiB) so `len() as u32` is exact, and it holds the declared phase
        // request decoded just above; nothing else can touch it while `&mut self` is borrowed for
        // the call.
        let returned = unsafe { callback(self.packet.as_mut_ptr(), self.packet.len() as u32) };
        let fatal = fatal_scope.take();
        let response = PacketView::decode_response(&self.packet).map_err(|error| {
            ManagedPhaseDispatchError(crate::script_fatal::with_fatal_context(
                format!("managed declared dispatch returned a malformed packet: {error}"),
                fatal.as_ref(),
            ))
        })?;
        let header = response.header();
        if returned != u32::from(header.status) {
            return Err(ManagedPhaseDispatchError(
                crate::script_fatal::with_fatal_context(
                    format!(
                        "managed dispatch return {returned} disagrees with response status {}",
                        u32::from(header.status)
                    ),
                    fatal.as_ref(),
                ),
            ));
        }
        if header.opcode != request_header.opcode
            || header.request_id != request_header.request_id
            || header.transaction_id != 0
            || header.storage_epoch != storage_epoch
        {
            return Err(ManagedPhaseDispatchError(
                crate::script_fatal::with_fatal_context(
                    "managed declared dispatch response identity does not match its request"
                        .to_owned(),
                    fatal.as_ref(),
                ),
            ));
        }
        if header.status == PacketStatus::Ok {
            response.validate_empty_body().map_err(|error| {
                ManagedPhaseDispatchError(crate::script_fatal::with_fatal_context(
                    format!("successful managed declared dispatch response has a body: {error}"),
                    fatal.as_ref(),
                ))
            })?;
            crate::script_fatal::bail_with_fatal(fatal);
            return Ok(());
        }
        let detail = response
            .utf8(
                header.payload_offset,
                header.payload_length,
                "managed declared dispatch error",
            )
            .unwrap_or("managed declared dispatch returned invalid UTF-8 detail");
        Err(ManagedPhaseDispatchError(
            crate::script_fatal::with_fatal_context(
                format!(
                    "managed declared dispatch failed with {:?}: {detail}",
                    header.status
                ),
                fatal.as_ref(),
            ),
        ))
    }
}

const fn align8(value: usize) -> usize {
    (value + 7) & !7
}

#[cfg(test)]
#[path = "tests/managed_phase_dispatch/mod.rs"]
mod tests;
