//! The counters of a capture as the window lists them.

use acacia_net::inspection::{NetInspection, NetStatsSnapshot, NetValidationStatsSnapshot};

/// A counter that is not zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Counter {
    pub(super) name: &'static str,
    pub(super) value: u64,
    /// Whether the game lost something or was handed something it cannot read.
    pub(super) trouble: bool,
}

/// The counters of `inspection` that are not zero, trouble first.
pub(super) fn counted(inspection: &NetInspection) -> Vec<Counter> {
    let trouble = |name, value| Counter {
        name,
        value,
        trouble: true,
    };
    let plain = |name, value| Counter {
        name,
        value,
        trouble: false,
    };
    let mut counters = vec![trouble("Events dropped", inspection.engine_events_dropped)];
    if let Some(stats) = &inspection.stats {
        let NetStatsSnapshot {
            connect_commands,
            cancel_connect_commands,
            disconnect_commands,
            send_commands,
            broadcast_commands,
            command_backpressure,
            command_byte_backpressure,
            command_disconnected,
            transport_errors,
            connections_opened,
            connections_closed,
            frames_sent,
            bytes_sent,
            transport_payloads_received,
            bytes_received,
            frames_received,
            frame_decode_errors,
            partial_frames,
            unknown_message_ids,
            raw_messages_routed,
            raw_inbox_messages_dropped,
            raw_inbox_bytes_dropped,
            typed_messages_routed,
            typed_inbox_messages_dropped,
            typed_inbox_bytes_dropped,
            typed_decode_errors,
            tap_messages_dropped,
            tap_bytes_dropped,
        } = *stats;
        counters.extend([
            trouble("Commands refused, queue full", command_backpressure),
            trouble("Commands refused, too many bytes queued", command_byte_backpressure),
            trouble("Commands refused, no driver", command_disconnected),
            trouble("Transport errors", transport_errors),
            trouble("Frame decode errors", frame_decode_errors),
            trouble("Partial frames", partial_frames),
            trouble("Unknown message ids", unknown_message_ids),
            trouble("Raw messages dropped", raw_inbox_messages_dropped),
            trouble("Raw bytes dropped", raw_inbox_bytes_dropped),
            trouble("Typed messages dropped", typed_inbox_messages_dropped),
            trouble("Typed bytes dropped", typed_inbox_bytes_dropped),
            trouble("Typed decode errors", typed_decode_errors),
            trouble("Tap messages dropped", tap_messages_dropped),
            trouble("Tap bytes dropped", tap_bytes_dropped),
            plain("Connections opened", connections_opened),
            plain("Connections closed", connections_closed),
            plain("Bytes received", bytes_received),
            plain("Payloads received", transport_payloads_received),
            plain("Frames received", frames_received),
            plain("Raw messages received", raw_messages_routed),
            plain("Typed messages received", typed_messages_routed),
            plain("Bytes sent", bytes_sent),
            plain("Frames sent", frames_sent),
            plain("Connect commands", connect_commands),
            plain("Cancel connect commands", cancel_connect_commands),
            plain("Disconnect commands", disconnect_commands),
            plain("Send commands", send_commands),
            plain("Broadcast commands", broadcast_commands),
        ]);
    }
    if let Some(validation) = &inspection.validation {
        let NetValidationStatsSnapshot {
            passes,
            owned_entities_seen,
            validator_invocations,
            missing_components,
            baselines_seeded,
            accepted,
            clamped,
            rejected,
        } = *validation;
        counters.extend([
            plain("Validation passes", passes),
            plain("Validation: owned entities seen", owned_entities_seen),
            plain("Validation: validators run", validator_invocations),
            plain("Validation: missing components", missing_components),
            plain("Validation: baselines seeded", baselines_seeded),
            plain("Validation: accepted", accepted),
            plain("Validation: clamped", clamped),
            plain("Validation: rejected", rejected),
        ]);
    }
    counters.retain(|counter| counter.value != 0);
    counters
}

#[cfg(test)]
#[path = "../tests/network/counters.rs"]
mod tests;
