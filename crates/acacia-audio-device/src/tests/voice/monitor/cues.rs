use super::*;
use crate::AudioState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;

fn clip() -> AudioClip {
    let mut clip = AudioClip::buffered(Arc::from([0.5; 1024]), 48_000, 1, 1024, 1024.0 / 48_000.0);
    // Deliberately unsorted: publication indices refer to metadata, not playback order or cue IDs.
    *acacia_audio_core::engine::clip_metadata_mut(&mut clip) = Arc::new(acacia_audio_core::AudioClipMetadata {
        cues: [64, 0]
            .map(|frame| acacia_audio_core::AudioCue {
                id: 123 + frame as u32,
                frame,
                ..Default::default()
            })
            .to_vec(),
        ..Default::default()
    });
    clip
}

#[test]
fn clip_cues_follow_playback_and_seek_and_explicit_positions_replace_them() {
    for (options, expected) in [
        (AudioPlayOptions::default(), vec![(1, 0), (0, 64)]),
        (
            AudioPlayOptions {
                use_clip_markers: false,
                ..Default::default()
            },
            vec![],
        ),
        (
            AudioPlayOptions {
                marker_positions: vec![32.0 / 48_000.0],
                ..Default::default()
            },
            vec![(0, 32)],
        ),
    ] {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(sender, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        let voice = audio.play(&clip(), &options).unwrap();
        let monitor = audio.voice_monitor(voice).unwrap();
        mixer.apply_command(receiver.recv().unwrap()).unwrap();
        let render = |mixer: &mut MixerEngine| {
            let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                mixer.render(&mut [0.0; 256], 256, 1, 48_000);
                mixer.advance_clock(256);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        };
        render(&mut mixer);
        let markers = || {
            std::iter::from_fn(|| monitor.read_marker())
                .map(|m| (m.index, m.dsp_sample))
                .collect::<Vec<_>>()
        };
        assert_eq!(markers(), expected);
        audio.seek(voice, 0.0).unwrap();
        mixer.apply_command(receiver.recv().unwrap()).unwrap();
        render(&mut mixer);
        assert_eq!(
            markers(),
            expected
                .iter()
                .map(|&(index, frame)| (index, frame + 352))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn long_clip_cues_keep_single_frame_precision_with_stream_offsets() {
    use acacia_audio_voice::voice::monitor::timeline::RenderProgress;
    let frame = (1u64 << 24) + 1;
    let cues = [acacia_audio_core::AudioCue {
        frame,
        ..Default::default()
    }];
    let rate = 48_000.0;
    for offset in [0.0, (frame - 2) as f64 / rate] {
        let start = (frame - 2) as f64 / rate - offset;
        let monitor = AudioVoiceMonitor::from_cues(
            &cues,
            rate as u32,
            start + offset,
            offset,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut writer = monitor.take_marker_writer().unwrap();
        monitor.record_progress(
            RenderProgress {
                start,
                end: start + 4.0 / rate,
                step: 1.0 / rate,
                frames: 4,
                dsp_sample: 100,
                loop_region: None,
                looping: false,
            },
            Some(&mut writer),
        );
        assert_eq!(
            monitor.read_marker(),
            Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker {
                index: 0,
                dsp_sample: 102
            })
        );
        assert_eq!(monitor.read_marker(), None);
    }
}

#[test]
fn invalid_clip_cues_fail_before_consuming_voice_capacity() {
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let mut clip = clip();
    Arc::make_mut(acacia_audio_core::engine::clip_metadata_mut(&mut clip)).cues[0].frame = 1025;
    assert!(audio.play(&clip, &AudioPlayOptions::default()).is_err());
    assert!(receiver.is_empty());
    assert_eq!(audio.voice_pool.virtual_count(), 0);
    assert!(
        audio
            .play(
                &clip,
                &AudioPlayOptions {
                    use_clip_markers: false,
                    ..Default::default()
                }
            )
            .is_ok()
    );
}
