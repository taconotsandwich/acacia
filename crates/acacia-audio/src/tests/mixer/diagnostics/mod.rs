use super::*;

#[test]
fn snapshot_reports_each_counter() {
    let diagnostics = AudioDiagnostics::default();
    diagnostics.reject_voice();
    diagnostics.reject_scheduled();
    diagnostics.drop_command();
    diagnostics.record_callback_deadline_miss();
    diagnostics.record_render_cost(Duration::from_micros(40), 480, 48_000);
    diagnostics.record_stream_cost(
        Duration::from_micros(120),
        crate::stream::io::IoCost {
            elapsed: Duration::from_micros(80),
            calls: 3,
            bytes: u64::from(u32::MAX) + 9,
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
    diagnostics.record_render_cost(Duration::from_millis(1), 480, 48_000);
    diagnostics.record_render_cost(Duration::from_millis(2), 960, 48_000);
    let value = diagnostics.snapshot();
    assert_eq!(
        (value.render_avg_percent, value.render_max_percent),
        (10.0, 10.0)
    );
    diagnostics.record_render_cost(Duration::from_millis(2), 48, 48_000);
    let value = diagnostics.snapshot();
    assert_eq!(value.render_max_percent, 200.0);
    assert_eq!(value.render_avg_percent, 21.875);
    diagnostics.record_render_cost(Duration::MAX, 0, 48_000);
    diagnostics.record_render_cost(Duration::MAX, 480, 0);
    assert_eq!(
        diagnostics.snapshot().render_avg_percent,
        value.render_avg_percent
    );
}
