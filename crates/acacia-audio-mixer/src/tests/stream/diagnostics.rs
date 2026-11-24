use super::*;

#[test]
fn cost_reset_rejects_old_work_and_preserves_lifetime_counters() {
    let diagnostics = AudioDiagnostics::default();
    diagnostics.reject_voice();
    diagnostics.record_callback_deadline_miss();
    let render = diagnostics.render_window();
    let stream = diagnostics.stream_window();
    diagnostics.reset_costs();
    diagnostics.record_render_cost(render, Duration::from_secs(10), 480, 48_000);
    diagnostics.record_stream_cost(
        stream,
        Duration::from_secs(20),
        acacia_audio_codec::stream::io::IoCost {
            elapsed: Duration::from_secs(1),
            calls: 3,
            bytes: 17,
            max_read_bytes: 0,
        },
    );
    let empty = diagnostics.snapshot();
    assert_eq!((empty.render_window, empty.stream_window), (1, 1));
    assert_eq!(
        (empty.render_measurements, empty.stream_measurements),
        (0, 0)
    );
    assert_eq!((empty.render_max_micros, empty.stream_max_micros), (0, 0));
    assert_eq!((empty.stream_io_calls, empty.stream_io_bytes), (3, 17));
    assert_eq!(
        (empty.voices_rejected, empty.callback_deadline_misses),
        (1, 1)
    );
    diagnostics.record_render_cost(1, Duration::from_micros(40), 480, 48_000);
    diagnostics.record_stream_cost(
        1,
        Duration::from_micros(70),
        acacia_audio_codec::stream::io::IoCost {
            elapsed: Duration::from_micros(20),
            calls: 1,
            bytes: 3,
            max_read_bytes: 0,
        },
    );
    let current = diagnostics.snapshot();
    assert_eq!(
        (current.render_measurements, current.stream_measurements),
        (1, 1)
    );
    assert_eq!(
        (current.render_avg_micros, current.stream_avg_micros),
        (40, 70)
    );
    assert_eq!(current.stream_processing_avg_micros, 50);
    assert_eq!((current.stream_io_calls, current.stream_io_bytes), (4, 20));
}

#[test]
fn snapshot_reports_each_counter() {
    let diagnostics = AudioDiagnostics::default();
    diagnostics.reject_voice();
    diagnostics.reject_scheduled();
    diagnostics.drop_command();
    diagnostics.record_callback_deadline_miss();
    diagnostics.record_render_cost(0, Duration::from_micros(40), 480, 48_000);
    diagnostics.record_stream_cost(
        0,
        Duration::from_micros(120),
        acacia_audio_codec::stream::io::IoCost {
            elapsed: Duration::from_micros(80),
            calls: 3,
            bytes: u64::from(u32::MAX) + 9,
            max_read_bytes: 0,
        },
    );
    diagnostics.record_output_underrun(11);
    diagnostics.record_stream_underrun(7);
    diagnostics.record_reclaim_overflow();

    assert_eq!(
        diagnostics.snapshot(),
        AudioDiagnosticsSnapshot {
            voices_rejected: 1,
            scheduled_rejected: 1,
            commands_dropped: 1,
            callback_deadline_misses: 1,
            render_avg_micros: 40,
            render_max_micros: 40,
            output_starvations: 1,
            output_underrun_frames: 11,
            stream_starvations: 1,
            stream_underrun_frames: 7,
            reclaim_overflow: 1,
            render_avg_percent: 0.4,
            render_max_percent: 0.4,
            stream_avg_micros: 120,
            stream_max_micros: 120,
            stream_processing_avg_micros: 40,
            stream_processing_max_micros: 40,
            stream_io_avg_micros: 80,
            stream_io_max_micros: 80,
            stream_io_calls: 3,
            stream_io_bytes: u64::from(u32::MAX) + 9,
            render_window: 0,
            render_measurements: 1,
            stream_window: 0,
            stream_measurements: 1,
        }
    );
}

#[test]
fn missing_output_is_distinct_from_callback_cost_and_stream_decoding() {
    let diagnostics = AudioDiagnostics::default();
    diagnostics.record_output_underrun(0);
    assert_eq!(diagnostics.snapshot(), AudioDiagnosticsSnapshot::default());
    diagnostics.record_output_underrun(u64::from(u32::MAX) + 128);
    let snapshot = diagnostics.snapshot();
    assert_eq!(snapshot.callback_deadline_misses, 0);
    assert_eq!(snapshot.stream_starvations, 0);
    assert_eq!(snapshot.output_starvations, 1);
    assert_eq!(snapshot.output_underrun_frames, u64::from(u32::MAX) + 128);
    diagnostics.record_callback_deadline_miss();
    assert_eq!(
        diagnostics.snapshot().output_underrun_frames,
        snapshot.output_underrun_frames
    );
}

#[test]
fn render_load_normalizes_each_block_and_reports_over_budget_work() {
    let diagnostics = AudioDiagnostics::default();
    diagnostics.record_render_cost(0, Duration::from_millis(1), 480, 48_000);
    diagnostics.record_render_cost(0, Duration::from_millis(2), 960, 48_000);
    let value = diagnostics.snapshot();
    assert_eq!(
        (value.render_avg_percent, value.render_max_percent),
        (10.0, 10.0)
    );
    diagnostics.record_render_cost(0, Duration::from_millis(2), 48, 48_000);
    let value = diagnostics.snapshot();
    assert_eq!(value.render_max_percent, 200.0);
    assert_eq!(value.render_avg_percent, 21.875);
    diagnostics.record_render_cost(0, Duration::MAX, 0, 48_000);
    diagnostics.record_render_cost(0, Duration::MAX, 480, 0);
    assert_eq!(
        diagnostics.snapshot().render_avg_percent,
        value.render_avg_percent
    );
}
