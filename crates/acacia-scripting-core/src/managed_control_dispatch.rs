use crate::dispatch::ManagedScriptDispatchPacketFn;
use crate::managed_packet_identity::{next_managed_dispatch_serial, next_managed_request_id};
use crate::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, MAX_PACKET_BYTES, MAX_PHASE_ENTRIES,
    MAX_TEXT_BYTES, Opcode, PACKET_HEADER_BYTES, PacketBuilder, PacketStatus, PacketView,
    ScriptDispatchControl, WireRange, WireRecord,
};

const MIN_PACKET_CAPACITY: usize = PACKET_HEADER_BYTES + MAX_TEXT_BYTES;

#[derive(Debug, Eq, PartialEq)]
pub struct ManagedControlDispatchError(String);

impl std::fmt::Display for ManagedControlDispatchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for ManagedControlDispatchError {}

#[derive(Default)]
pub struct ManagedControlPacket {
    packet: Vec<u8>,
    crossing_count: u64,
    crossing_bytes: u64,
}

impl ManagedControlPacket {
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
        control: ScriptDispatchControl,
        entries: &[DispatchLifecycleEntry],
    ) -> Result<(), ManagedControlDispatchError> {
        assert_ne!(storage_epoch, 0, "managed dispatch storage epoch is zero");
        assert!(matches!(
            control,
            ScriptDispatchControl::Awake
                | ScriptDispatchControl::Enable
                | ScriptDispatchControl::Disable
                | ScriptDispatchControl::Destroy
        ));
        assert!(!entries.is_empty());
        assert!(entries.len() <= MAX_PHASE_ENTRIES);

        let entries_offset = align8(PACKET_HEADER_BYTES + DispatchControlRecord::SIZE);
        let used_bytes = entries_offset
            .checked_add(
                entries
                    .len()
                    .checked_mul(DispatchLifecycleEntry::SIZE)
                    .expect("lifecycle entry bytes overflow"),
            )
            .expect("lifecycle control packet size overflow");
        let capacity = used_bytes.max(MIN_PACKET_CAPACITY);
        assert!(capacity <= MAX_PACKET_BYTES);
        self.packet.resize(capacity, 0);

        let request_id = next_managed_request_id();
        let record = DispatchControlRecord {
            control,
            flags: 0,
            entries_offset: u32::try_from(entries_offset)
                .expect("lifecycle entry offset exceeds u32"),
            entry_count: u32::try_from(entries.len()).expect("lifecycle entry count exceeds u32"),
            dispatch_serial: next_managed_dispatch_serial(),
            context_entity_bits: 0,
        };
        let request_header = {
            let mut builder =
                PacketBuilder::new(&mut self.packet, Opcode::DispatchControl, request_id)
                    .expect("failed to allocate lifecycle control packet");
            let top = builder
                .append_records(&[record], "lifecycle control")
                .expect("failed to encode lifecycle control");
            builder
                .set_top_level_records(top, 1)
                .expect("failed to set lifecycle control record");
            let encoded_entries = builder
                .append_records(entries, "lifecycle control entries")
                .expect("failed to encode lifecycle control entries");
            assert_eq!(encoded_entries.offset(), record.entries_offset);
            assert_eq!(
                encoded_entries.length() as usize,
                entries.len() * DispatchLifecycleEntry::SIZE
            );
            builder.set_byte_payload(
                WireRange::bytes(
                    record.entries_offset,
                    u32::try_from(entries.len() * DispatchLifecycleEntry::SIZE)
                        .expect("lifecycle entry bytes exceed u32"),
                    "lifecycle control tail",
                )
                .expect("invalid lifecycle control tail"),
            );
            builder.header_mut().storage_epoch = storage_epoch;
            let used = builder
                .finish()
                .expect("failed to finish lifecycle control packet");
            assert_eq!(used, used_bytes);
            PacketView::decode_request(&self.packet)
                .expect("lifecycle control request is invalid")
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
        // SAFETY: `ManagedScriptDispatchPacketFn` expects a pointer to one bounded request packet
        // and its full writable capacity. `self.packet` was resized to `capacity` above (asserted
        // at most `MAX_PACKET_BYTES`, 16 MiB, so the `u32` cast is exact) and holds the lifecycle
        // request just encoded and decoded; `as_mut_ptr` and `len` cover that whole initialized
        // buffer, which `&mut self` keeps exclusive until the callback returns.
        let returned = unsafe { callback(self.packet.as_mut_ptr(), self.packet.len() as u32) };
        let fatal = fatal_scope.take();
        let response = PacketView::decode_response(&self.packet).map_err(|error| {
            ManagedControlDispatchError(crate::script_fatal::with_fatal_context(
                format!("managed lifecycle dispatch returned a malformed packet: {error}"),
                fatal.as_ref(),
            ))
        })?;
        let header = response.header();
        if returned != u32::from(header.status) {
            return Err(ManagedControlDispatchError(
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
            return Err(ManagedControlDispatchError(
                crate::script_fatal::with_fatal_context(
                    "managed lifecycle dispatch response identity does not match its request"
                        .to_owned(),
                    fatal.as_ref(),
                ),
            ));
        }
        if header.status == PacketStatus::Ok {
            response.validate_empty_body().map_err(|error| {
                ManagedControlDispatchError(crate::script_fatal::with_fatal_context(
                    format!("successful managed lifecycle dispatch response has a body: {error}"),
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
                "managed lifecycle dispatch error",
            )
            .unwrap_or("managed lifecycle dispatch returned invalid UTF-8 detail");
        Err(ManagedControlDispatchError(
            crate::script_fatal::with_fatal_context(
                format!(
                    "managed lifecycle dispatch failed with {:?}: {detail}",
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
#[path = "tests/managed_control_dispatch/mod.rs"]
mod tests;
