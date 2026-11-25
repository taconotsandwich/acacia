use super::*;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::state::options::PlayOptions;

fn render_markers(
    source_rate: u32,
    playback_rate: f32,
    chunk: usize,
    streamed: bool,
    imported: bool,
) -> Vec<acacia_audio_voice::voice::monitor::VoiceMarker> {
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let mut clip = AudioClip::buffered(
        Arc::from([0.25; 32]),
        source_rate,
        1,
        32,
        32.0 / f64::from(source_rate),
    );
    if imported {
        clip.metadata = Arc::new(acacia_audio_core::AudioClipMetadata {
            cues: [0, 7, 9, 18]
                .map(|frame| acacia_audio_core::AudioCue {
                    frame,
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        });
    }
    let voice = audio
        .play(
            &clip,
            &PlayOptions {
                playback_rate,
                loop_region: Some(7..19),
                marker_positions: if imported {
                    Vec::new()
                } else {
                    [0, 7, 9, 18]
                        .map(|frame| frame as f32 / source_rate as f32)
                        .to_vec()
                },
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    let command = receiver.recv().unwrap();
    let mut producer = None;
    let command = if streamed {
        let AudioCommand::PlayVoice {
            voice_id, start, ..
        } = command
        else {
            unreachable!()
        };
        let (mut writer, stream) =
            acacia_audio_voice::voice::stream::streaming_voice(source_rate, 1).unwrap();
        writer.write_interleaved(&vec![0.25; writer.capacity_frames()]);
        producer = Some(writer);
        AudioCommand::PlayStream {
            voice_id,
            stream,
            release: None,
            start,
        }
    } else {
        command
    };
    mixer.apply_command(command).unwrap();
    for start in (0..128).step_by(chunk) {
        let frames = chunk.min(128 - start);
        mixer.render(&mut vec![0.0; frames], frames, 1, 48_000);
        mixer.advance_clock(frames as u64);
    }
    assert_eq!(monitor.dropped_markers(), 0);
    if let Some(producer) = producer {
        assert_eq!(producer.underrun_frames(), 0);
    }
    std::iter::from_fn(|| monitor.poll_marker()).collect()
}

fn expected_markers(
    rate: u32,
    playback_rate: f32,
) -> Vec<acacia_audio_voice::voice::monitor::VoiceMarker> {
    let effective_rate = (f64::from(rate) * f64::from(playback_rate)).max(1.0) as u64;
    let mut occurrences = vec![(0, 0)];
    for (index, position) in [(1, 7), (2, 9), (3, 18)] {
        let mut frame = position;
        while frame * 48_000 <= 128 * effective_rate {
            occurrences.push((frame, index));
            frame += 12;
        }
    }
    occurrences.sort_unstable();
    occurrences
        .into_iter()
        .map(
            |(frame, index)| acacia_audio_voice::voice::monitor::VoiceMarker {
                index,
                dsp_sample: (frame * 48_000).div_ceil(effective_rate),
            },
        )
        .collect()
}

#[test]
fn fractional_loop_markers_match_source_frame_crossings_for_every_callback_size() {
    for rate in [8_000, 44_100, 48_000] {
        for playback_rate in [0.7, 1.0, 1.3] {
            let expected = expected_markers(rate, playback_rate);
            for imported in [false, true] {
                for streamed in [false, true] {
                    for chunk in [1, 3, 7, 32, 128] {
                        assert_eq!(
                            render_markers(rate, playback_rate, chunk, streamed, imported),
                            expected,
                            "rate={rate}, playback_rate={playback_rate}, chunk={chunk}, streamed={streamed}, imported={imported}"
                        );
                    }
                }
            }
        }
    }
}
