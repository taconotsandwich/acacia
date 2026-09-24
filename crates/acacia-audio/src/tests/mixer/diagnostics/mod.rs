use super::*;

#[test]
fn snapshot_reports_each_counter() {
    let diagnostics = AudioDiagnostics::default();
    diagnostics.reject_voice();
    diagnostics.reject_scheduled();
    diagnostics.drop_command();
    diagnostics.record_callback_deadline_miss();
    diagnostics.record_render_cost(Duration::from_micros(40));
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
