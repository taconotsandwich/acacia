use acacia_audio_dsp::time_pitch::TimePitchProcessor;
use acacia_audio_dsp::testing::TIME_PITCH_WINDOW as WINDOW;
use acacia_audio_mixer::voice::monitor::VoiceMonitorInternal;

#[test]
fn processed_loop_markers_use_audible_source_time_at_fractional_tempo() {
    let mut processor = TimePitchProcessor::new(
        1,
        48_000,
        WINDOW,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let monitor = crate::VoiceMonitor::new(
        &[0.05],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut writer = monitor.take_marker_writer().unwrap();
    let mut output = [0.0];
    let mut rendered = 0u64;
    for index in 0..32_000 {
        let pitch = [0.25, 4.0, 1.3][index / 113 % 3];
        assert!(processor.push(&[0.0], 0.7, pitch));
        while let Some(position) = processor.pop(&mut output) {
            monitor.record_progress(
                crate::voice::monitor::RenderProgress {
                    start: position.frame % 4800.0 / 48_000.0,
                    end: (position.frame + position.step) % 4800.0 / 48_000.0,
                    step: position.step / 48_000.0,
                    frames: 1,
                    dsp_sample: 100 + rendered,
                    loop_region: Some(0.0..0.1),
                    looping: true,
                },
                Some(&mut writer),
            );
            rendered += 1;
        }
    }
    let mut iteration = 0;
    while let Some(marker) = monitor.poll_marker() {
        let expected = 100 + ((2400.0 + iteration as f64 * 4800.0) / 0.7).ceil() as u64;
        assert_eq!(marker.dsp_sample, expected);
        iteration += 1;
    }
    assert!(iteration >= 6);
    assert_eq!(monitor.dropped_markers(), 0);
    assert!((monitor.played_seconds() - rendered as f64 * 0.7 / 48_000.0).abs() < 1e-9);
}
