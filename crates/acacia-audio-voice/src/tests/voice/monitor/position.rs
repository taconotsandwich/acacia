use crate::voice::monitor::{AudioVoiceMonitor, AudioVoiceMonitorInternal, RenderProgress};

#[test]
fn the_position_starts_at_the_start_and_follows_rebases_and_rendered_blocks() {
    let memory = acacia_audio_core::AudioMemory::default();
    let monitor = AudioVoiceMonitor::new(&[], 48_000, 2.5, 0.0, &memory).unwrap();
    assert_eq!(monitor.position_seconds(), 2.5);
    monitor.rebase(0.25, 0.5);
    assert_eq!(monitor.position_seconds(), 0.75);
    monitor.record_progress(
        RenderProgress {
            start: 0.25,
            end: 0.375,
            step: 1.0 / 48_000.0,
            frames: 6_000,
            dsp_sample: 0,
            loop_region: None,
            looping: false,
        },
        None,
    );
    assert_eq!(monitor.position_seconds(), 0.875);
    assert_eq!(monitor.played_seconds(), 0.125);
}
