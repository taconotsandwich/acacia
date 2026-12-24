use super::*;

fn rows(counters: &[Counter], trouble: bool) -> Vec<(&'static str, u64)> {
    counters
        .iter()
        .filter(|counter| counter.trouble == trouble)
        .map(|counter| (counter.name, counter.value))
        .collect()
}

#[test]
fn each_counter_is_listed_with_its_value_and_the_lost_and_unreadable_are_trouble() {
    let inspection = NetInspection {
        engine_events_dropped: 1,
        stats: Some(NetStatsSnapshot {
            connect_commands: 101,
            cancel_connect_commands: 102,
            disconnect_commands: 103,
            send_commands: 104,
            broadcast_commands: 105,
            command_backpressure: 2,
            command_byte_backpressure: 3,
            command_disconnected: 4,
            transport_errors: 5,
            connections_opened: 106,
            connections_closed: 107,
            frames_sent: 108,
            bytes_sent: 109,
            transport_payloads_received: 110,
            bytes_received: 111,
            frames_received: 112,
            frame_decode_errors: 6,
            partial_frames: 7,
            unknown_message_ids: 8,
            raw_messages_routed: 113,
            raw_inbox_messages_dropped: 9,
            raw_inbox_bytes_dropped: 10,
            typed_messages_routed: 114,
            typed_inbox_messages_dropped: 11,
            typed_inbox_bytes_dropped: 12,
            typed_decode_errors: 13,
            tap_messages_dropped: 14,
            tap_bytes_dropped: 15,
        }),
        validation: Some(NetValidationStatsSnapshot {
            passes: 201,
            owned_entities_seen: 202,
            validator_invocations: 203,
            missing_components: 204,
            baselines_seeded: 205,
            accepted: 206,
            clamped: 207,
            rejected: 208,
        }),
        ..NetInspection::default()
    };

    let counters = counted(&inspection);

    assert_eq!(
        rows(&counters, true),
        [
            ("Events dropped", 1),
            ("Commands refused, queue full", 2),
            ("Commands refused, too many bytes queued", 3),
            ("Commands refused, no driver", 4),
            ("Transport errors", 5),
            ("Frame decode errors", 6),
            ("Partial frames", 7),
            ("Unknown message ids", 8),
            ("Raw messages dropped", 9),
            ("Raw bytes dropped", 10),
            ("Typed messages dropped", 11),
            ("Typed bytes dropped", 12),
            ("Typed decode errors", 13),
            ("Tap messages dropped", 14),
            ("Tap bytes dropped", 15),
        ]
    );
    assert_eq!(
        rows(&counters, false),
        [
            ("Connections opened", 106),
            ("Connections closed", 107),
            ("Bytes received", 111),
            ("Payloads received", 110),
            ("Frames received", 112),
            ("Raw messages received", 113),
            ("Typed messages received", 114),
            ("Bytes sent", 109),
            ("Frames sent", 108),
            ("Connect commands", 101),
            ("Cancel connect commands", 102),
            ("Disconnect commands", 103),
            ("Send commands", 104),
            ("Broadcast commands", 105),
            ("Validation passes", 201),
            ("Validation: owned entities seen", 202),
            ("Validation: validators run", 203),
            ("Validation: missing components", 204),
            ("Validation: baselines seeded", 205),
            ("Validation: accepted", 206),
            ("Validation: clamped", 207),
            ("Validation: rejected", 208),
        ]
    );
}

#[test]
fn a_counter_that_is_zero_is_left_out() {
    let mut inspection = NetInspection::default();
    assert_eq!(counted(&inspection), []);

    inspection.stats = Some(NetStatsSnapshot {
        bytes_sent: 5,
        ..NetStatsSnapshot::default()
    });
    inspection.validation = Some(NetValidationStatsSnapshot::default());
    assert_eq!(
        counted(&inspection),
        [Counter {
            name: "Bytes sent",
            value: 5,
            trouble: false
        }]
    );
}
