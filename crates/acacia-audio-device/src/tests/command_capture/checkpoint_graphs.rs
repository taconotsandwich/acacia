use crate::command_capture::AudioCommandReplay;
use crate::command_capture::RecordedSource;
use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::AudioCodec;
use acacia_audio_core::clip::AudioWaveform;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::AudioGraphPin;
use acacia_audio_source_graph::AudioGraphSignal;
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_source_graph::AudioSourceGraph;
use acacia_audio_source_graph::AudioSourceGraphOptions;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_audio_voice::voice::granular::AudioGranularOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
#[cfg(feature = "wav")]
use acacia_audio_voice::voice::stream::streaming_voice_with_latency;

use super::*;
use acacia_audio_source_graph::engine::replacement::GraphVoice;
use acacia_audio_source_graph::engine::replacement::GraphVoiceInternal;
use std::sync::Arc;

pub(super) fn source(kind: SourceGraphNodeKind, channels: u16, clip: &Arc<AudioClip>) -> AudioSourceGraph {
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(1, kind)
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "gain".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(0.73)),
            },
        )
        .node(3, SourceGraphNodeKind::Gain { channels, gain: 1.0 })
        .node(
            4,
            SourceGraphNodeKind::Effect {
                effect: AudioEffectConfig::Delay {
                    time_ms: 3.7,
                    feedback: 0.3,
                    mix: 0.7,
                }
                .into(),
                channels,
            },
        )
        .node(
            5,
            SourceGraphNodeKind::Delay {
                signal: AudioGraphSignal::Audio { channels },
                frames: 37,
            },
        )
        .connect(AudioGraphPin::new(1, "audio"), AudioGraphPin::new(3, "audio"))
        .connect(AudioGraphPin::new(2, "out"), AudioGraphPin::new(3, "gain"))
        .connect(AudioGraphPin::new(3, "audio"), AudioGraphPin::new(4, "audio"))
        .connect(AudioGraphPin::new(4, "audio"), AudioGraphPin::new(5, "in"))
        .output("audio", AudioGraphPin::new(5, "out"));
    definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48000,
            AudioSourceGraphOptions {
                tail_seconds: 0.01,
                ..Default::default()
            },
            |_| Some(Arc::clone(clip)),
        )
        .unwrap()
}

fn clip_node() -> SourceGraphNodeKind {
    SourceGraphNodeKind::Clip {
        clip: "tone".into(),
        channels: 1,
        looping: true,
        autoplay: true,
    }
}

#[test]
fn command_capture_checkpoint_preserves_running_scheduled_and_paused_graphs() {
    let clip = Arc::new(clip());
    for (kind, channels) in [
        (clip_node(), 1),
        (
            SourceGraphNodeKind::Oscillator {
                options: AudioOscillatorOptions {
                    waveform: AudioWaveform::Noise,
                    noise_seed: 931,
                    ..Default::default()
                },
            },
            1,
        ),
        (
            SourceGraphNodeKind::Granular {
                clip: "tone".into(),
                autoplay: true,
                options: AudioGranularOptions {
                    grains_per_second: 739.0,
                    grain_seconds: 0.021,
                    seed: 719,
                    ..Default::default()
                },
            },
            2,
        ),
    ] {
        let source = source(kind, channels, &clip);
        for paused in [false, true] {
            let mut run = Run::new();
            let voice = run
                .audio
                .play(
                    &source,
                    &AudioPlayOptions {
                        playback_rate: 0.713,
                        fade_in: AudioFade::linear(0.017),
                        ..Default::default()
                    },
                )
                .unwrap();
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.41), 17)
                .unwrap();
            run.audio
                .play(
                    &source,
                    &AudioPlayOptions {
                        volume: 0.27,
                        start_at: Some(373.into()),
                        ..Default::default()
                    },
                )
                .unwrap();
            run.render(211);
            if paused {
                run.audio.pause(voice).unwrap();
                run.render(13);
            }
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(13);
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.31), 257)
                .unwrap();
            if paused {
                run.render(59);
                run.audio.resume(voice).unwrap();
            }
            run.render(413);
            run.audio.key_off(voice).unwrap();
            run.render(719);
            let log = checkpoint::finish(run, capture);
            assert_eq!(log.status.applied_graph_inputs, 1);
            let state = log.checkpoint.unwrap();
            assert_eq!(state.active.iter().flatten().count(), 1);
            assert_eq!(state.scheduled.iter().flatten().count(), 1);
            for saved in state.active.iter().chain(&state.scheduled).flatten() {
                let RecordedSource::Graph { graph, .. } = &saved.voice.playback.source else {
                    panic!()
                };
                assert!(graph.history.is_some());
            }
        }
    }
}

#[test]
fn command_capture_checkpoint_retains_graph_assets_after_live_owners_are_released() {
    for cached in [false, true] {
        if cached && !cfg!(feature = "wav") {
            continue;
        }
        let data: Arc<[f32]> = streams::pcm(16000, 1).into();
        let weak = Arc::downgrade(&data);
        let clip = Arc::new(if cached {
            acacia_audio_core::engine::streaming_clip(
                Default::default(),
                AudioCodec::Wav,
                24000,
                1,
                16000,
                16000.0 / 24000.0,
            )
        } else {
            AudioClip::buffered(Arc::clone(&data), 24000, 1, 16000, 16000.0 / 24000.0)
        });
        let source = source(clip_node(), 1, &clip);
        let mut renderer = source
            .0
            .instantiate_clips(
                &acacia_audio_core::AudioMemory::default(),
                &mut |_, clip, looping, autoplay| {
                    acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip::with_source(
                        clip,
                        48000,
                        looping,
                        autoplay,
                        &acacia_audio_core::AudioMemory::default(),
                        || {
                            Ok(acacia_audio_mixer::mixer::state::VoiceSampleSource::Buffer(Arc::clone(
                                &data,
                            )))
                        },
                    )
                    .map(|clip| clip as Box<dyn acacia_audio_source_graph::engine::clip::GraphClip>)
                },
            )
            .unwrap();
        renderer.control.take();
        let mut run = Run::new();
        run.audio
            .try_send(AudioCommand::PlaySourceGraph {
                voice_id: AudioVoiceId::from_raw(71),
                graph: GraphVoice::new(renderer).unwrap(),
                start: VoiceStart {
                    playback_rate: 0.719,
                    ..Default::default()
                },
            })
            .unwrap();
        run.render(211);
        assert!(run.mixer.active_voices.get(&AudioVoiceId::from_raw(71)).is_some());
        let capture = run
            .audio
            .capture_commands(AudioCommandCaptureOptions {
                max_checkpoint_bytes: 512 * 1024,
                ..Default::default()
            })
            .unwrap();
        run.samples.clear();
        run.render(313);
        assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
        run.audio
            .stop(AudioVoiceId::from_raw(71), AudioFade::IMMEDIATE)
            .unwrap();
        run.render(17);
        capture.stop();
        let expected = std::mem::take(&mut run.samples);
        drop(run);
        drop(source);
        drop(clip);
        drop(data);
        assert!(weak.upgrade().is_some());
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert!(log.status.checkpoint_bytes >= 16000 * 4);
        let bytes = serde_json::to_vec(&log).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..3 {
                let capture = &capture;
                let bytes = &bytes;
                scope.spawn(move || assert_eq!(*bytes, serde_json::to_vec(&capture.snapshot()).unwrap()));
            }
        });
        drop(capture);
        assert!(weak.upgrade().is_none());
        assert_eq!(replay(log, &[1, 19, 127]), expected);
    }
}

#[cfg(feature = "wav")]
#[test]
fn command_capture_checkpoint_preserves_graph_streams_across_repeated_recordings() {
    let clip = Arc::new(acacia_audio_core::engine::streaming_clip(
        Default::default(),
        AudioCodec::Wav,
        24000,
        1,
        16000,
        16000.0 / 24000.0,
    ));
    let source = source(clip_node(), 1, &clip);
    let (mut producer, stream) = streaming_voice_with_latency(24000, 1, 120).unwrap();
    producer.write_interleaved(&streams::pcm(1900, 1));
    producer.prime();
    let mut stream = Some(stream);
    let mut renderer = source
        .0
        .instantiate_clips(
            &acacia_audio_core::AudioMemory::default(),
            &mut |_, clip, looping, autoplay| {
                acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip::with_source(
                    clip,
                    48000,
                    looping,
                    autoplay,
                    &acacia_audio_core::AudioMemory::default(),
                    || {
                        Ok(acacia_audio_mixer::mixer::state::VoiceSampleSource::Stream(
                            stream.take().unwrap().claim(),
                        ))
                    },
                )
                .map(|clip| clip as Box<dyn acacia_audio_source_graph::engine::clip::GraphClip>)
            },
        )
        .unwrap();
    renderer.control.take();
    let mut run = Run::new();
    run.audio
        .try_send(AudioCommand::PlaySourceGraph {
            voice_id: AudioVoiceId::from_raw(71),
            graph: GraphVoice::new(renderer).unwrap(),
            start: VoiceStart {
                playback_rate: 0.719,
                ..Default::default()
            },
        })
        .unwrap();
    run.render(211);
    assert!(run.mixer.active_voices.get(&AudioVoiceId::from_raw(71)).is_some());
    for _ in 0..3 {
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(71);
        producer.flush_with_test_hook(|| run.render(17));
        producer.write_interleaved(&streams::pcm(613, 1));
        producer.prime();
        run.render(613);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(log.checkpoint.as_ref().unwrap().active.iter().flatten().count(), 1);
        assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
        assert_eq!(replay(log, &[1, 19, 117]), run.samples);
        drop(capture);
    }
}

#[test]
fn command_capture_checkpoint_charges_graph_pcm_before_copying_and_keeps_playback_alive() {
    let clip = Arc::new(AudioClip::buffered(streams::pcm(96000, 1).into(), 48000, 1, 96000, 2.0));
    let source = source(clip_node(), 1, &clip);
    let mut run = Run::new();
    run.audio.play(&source, &AudioPlayOptions::default()).unwrap();
    run.render(211);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 65536,
            ..Default::default()
        })
        .unwrap();
    run.samples.clear();
    run.render(17);
    capture.stop();
    assert_eq!(
        capture.snapshot().status.checkpoint,
        AudioCheckpointStatus::CapacityExceeded
    );
    assert_eq!(capture.snapshot().status.checkpoint_bytes, 65536);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
    drop(capture);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 1024 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.samples.clear();
    run.render(317);
    let log = checkpoint::finish(run, capture);
    assert!(log.status.checkpoint_bytes >= 96000 * 4);
    assert!(log.status.checkpoint_bytes < 1024 * 1024);
    for fault in 0..3 {
        let mut broken = log.clone();
        let state = broken.checkpoint.as_mut().unwrap();
        let voice = state.active.iter_mut().flatten().next().unwrap();
        let RecordedSource::Graph { graph, .. } = &mut voice.voice.playback.source else {
            panic!()
        };
        match fault {
            0 => graph.history = None,
            1 => {
                graph.history.as_mut().unwrap().pop();
            }
            2 => graph.id = 0,
            _ => unreachable!(),
        }
        assert!(AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err());
    }
}
