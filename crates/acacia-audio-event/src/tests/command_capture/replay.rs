use super::*;
use crate::*;
use acacia_audio_clock::FadeShape;
use acacia_audio_core::{BusId, VoiceId, clip::AudioClip, clip::Waveform};

use acacia_audio_clock::EffectTarget;
use acacia_audio_device::{
    AudioState, command_capture::AudioCommandCaptureLog, command_capture::AudioCommandReplay,
    command_capture::RecordedAudioCommand, command_capture::RecordedSource,
};
use acacia_audio_effects::dsp::DspEffectConfig;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    channels::soundfield::AmbisonicOptions, command::AudioCommand, command::VoiceStart,
    command_capture::AudioCommandCaptureOptions, command_capture::AudioCommandDisposition,
    command_capture::AudioRecordedRenderBlock, config::AudioConfig, state::options::PlayOptions,
    voice::fade::Fade, voice::granular::GranularOptions, voice::oscillator::OscillatorOptions,
    voice::time_stretch::TimeStretchOptions, voice::time_stretch::TimeStretchQuality,
};

#[cfg(feature = "analysis")]
#[path = "analyzers.rs"]
mod analyzers;
mod attenuation;
#[cfg(feature = "dimension-3d")]
#[path = "audio_objects.rs"]
mod audio_objects;
#[path = "bus_graph_state.rs"]
mod bus_graph_state;
#[path = "checkpoint.rs"]
mod checkpoint;
#[cfg(feature = "analysis")]
#[path = "checkpoint_analyzers.rs"]
mod checkpoint_analyzers;
#[path = "checkpoint_compensation.rs"]
mod checkpoint_compensation;
#[path = "checkpoint_graph_controls.rs"]
mod checkpoint_graph_controls;
#[cfg(feature = "wav")]
#[path = "checkpoint_graph_replacement_streams.rs"]
mod checkpoint_graph_replacement_streams;
#[path = "checkpoint_graph_replacements.rs"]
mod checkpoint_graph_replacements;
#[path = "checkpoint_graphs.rs"]
mod checkpoint_graphs;
#[path = "checkpoint_groups.rs"]
mod checkpoint_groups;
#[path = "checkpoint_samples.rs"]
mod checkpoint_samples;
#[path = "checkpoint_seeks.rs"]
mod checkpoint_seeks;
#[path = "checkpoint_streams.rs"]
mod checkpoint_streams;
#[path = "checkpoint_transition_sources.rs"]
mod checkpoint_transition_sources;
#[path = "checkpoint_transitions.rs"]
mod checkpoint_transitions;
#[path = "container.rs"]
mod container;
#[path = "effect_snapshots.rs"]
mod effect_snapshots;
#[path = "effects.rs"]
mod effects;
#[path = "external_sidechain.rs"]
mod external_sidechain;
#[cfg(all(feature = "wav", not(target_arch = "wasm32")))]
#[path = "file_capture.rs"]
mod file_capture;
#[path = "generator_state.rs"]
mod generator_state;
#[path = "graph_state.rs"]
mod graph_state;
#[cfg(all(feature = "wav", not(target_arch = "wasm32")))]
#[path = "graph_streams.rs"]
mod graph_streams;
#[path = "graphs.rs"]
mod graphs;
#[path = "groups.rs"]
mod groups;
#[path = "hdr.rs"]
mod hdr;
#[cfg(feature = "convolution")]
#[path = "initial_presets.rs"]
mod initial_presets;
#[path = "matrices.rs"]
mod matrices;
#[path = "memory.rs"]
mod memory;
#[path = "midi.rs"]
mod midi;
#[path = "mixer.rs"]
mod mixer;
#[cfg(feature = "analysis")]
#[path = "onset.rs"]
mod onset;
#[path = "pcm.rs"]
mod pcm;
#[path = "prepared_automation.rs"]
mod prepared_automation;
#[path = "queue_memory.rs"]
mod queue_memory;
#[path = "recordings.rs"]
mod recordings;
#[cfg(feature = "dimension-3d")]
#[path = "reflect.rs"]
mod reflect;
#[path = "schedule.rs"]
mod schedule;
#[path = "secondary_output.rs"]
mod secondary_output;
#[path = "spatializers.rs"]
mod spatializers;
#[path = "streams.rs"]
mod streams;
#[path = "time_stretch_state.rs"]
mod time_stretch_state;
#[path = "transition_streams.rs"]
mod transition_streams;
#[path = "transitions.rs"]
mod transitions;
#[path = "virtual_behavior.rs"]
mod virtual_behavior;
#[path = "voice_history.rs"]
mod voice_history;
#[path = "voice_paths.rs"]
mod voice_paths;
#[path = "voice_transport.rs"]
mod voice_transport;

struct Run {
    audio: AudioState,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    mixer: MixerEngine,
    samples: Vec<f32>,
}

impl Run {
    fn new() -> Self {
        let config = AudioConfig {
            buffer_size: 64,
            physical_voices: 4,
            virtual_voices: 4,
            ..Default::default()
        };
        Self::configured(config)
    }

    fn configured(config: AudioConfig) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(128);
        let audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        Self {
            audio,
            rx,
            mixer,
            samples: Vec::new(),
        }
    }

    fn render(&mut self, frames: usize) {
        for command in self.rx.try_iter() {
            let operations =
                acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                    self.mixer.apply_command(command).unwrap();
                });
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);
        }
        let mut samples = vec![0.0; frames * 2];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                self.mixer.render(&mut samples, frames, 2, 48000);
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        self.mixer.clock.advance(frames as u64);
        self.mixer.drain_reclaims();
        self.samples.extend(samples);
    }
}

fn replay(log: AudioCommandCaptureLog, chunks: &[usize]) -> Vec<f32> {
    let serialized = serde_json::to_vec(&log).unwrap();
    let restored = serde_json::from_slice(&serialized).unwrap();
    let mut replay =
        AudioCommandReplay::new(restored, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    let mut index = 0;
    while !replay.is_finished() {
        let mut output = vec![99.0; chunks[index % chunks.len()] * usize::from(replay.channels())];
        let frames = replay.render(&mut output).unwrap();
        assert!(frames > 0 || replay.is_finished());
        let used = frames * usize::from(replay.channels());
        assert!(output[used..].iter().all(|sample| *sample == 0.0));
        samples.extend_from_slice(&output[..used]);
        index += 1;
    }
    assert_eq!(replay.position_frames(), replay.total_frames());
    assert_eq!(replay.sample_rate(), 48000);
    samples
}

fn clip() -> AudioClip {
    let samples: Vec<_> = (0..256)
        .map(|index| (index as f32 * 0.37).sin() * 0.4)
        .collect();
    AudioClip::buffered(samples.into(), 24000, 1, 256, 256.0 / 24000.0)
}

#[test]
fn command_capture_replay_preserves_buffered_samples_controls_and_callback_boundaries() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = clip();
    let voice = run
        .audio
        .play(
            &source,
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(13);
    run.audio.set_pan(voice, -0.7).unwrap();
    run.audio
        .set_volume(
            voice,
            0.65,
            Fade {
                seconds: 0.002,
                shape: FadeShape::Linear,
            },
        )
        .unwrap();
    run.render(129);
    run.audio.set_paused(true).unwrap();
    run.render(7);
    run.audio.set_paused(false).unwrap();
    run.audio
        .try_send(AudioCommand::SeekVoice {
            voice_id: voice,
            frame: 17,
        })
        .unwrap();
    run.audio.set_playback_rate(voice, 1.2).unwrap();
    run.render(64);
    run.audio
        .try_send(AudioCommand::SetVoiceLoop {
            voice_id: voice,
            looping: true,
            loop_region: Some(16..128),
        })
        .unwrap();
    run.render(255);
    run.audio
        .try_send(AudioCommand::StopVoice {
            voice_id: voice,
            fade: Fade::NONE,
        })
        .unwrap();
    run.render(71);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(
        log.render_blocks
            .iter()
            .map(|block| block.frames)
            .collect::<Vec<_>>(),
        [13, 129, 7, 64, 255, 71]
    );
    assert!(log.render_blocks[2].paused);
    assert_eq!(
        log.render_blocks[3].dsp_sample,
        log.render_blocks[2].dsp_sample
    );
    let expected = std::mem::take(&mut run.samples);
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    drop(source);
    drop(run);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}

#[test]
fn command_capture_replay_retains_oscillator_and_granular_random_seeds() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let oscillator = run
        .audio
        .play_oscillator(
            OscillatorOptions {
                waveform: Waveform::Noise,
                noise_seed: 731,
                ..Default::default()
            },
            &PlayOptions {
                volume: 0.2,
                ..Default::default()
            },
        )
        .unwrap();
    let granular = GranularOptions {
        seed: 918,
        grains_per_second: 400.0,
        ..Default::default()
    };
    let source = clip();
    let grain = run
        .audio
        .play_granular(&source, granular, &PlayOptions::default())
        .unwrap();
    run.render(129);
    run.audio
        .set_oscillator(
            oscillator,
            OscillatorOptions {
                waveform: Waveform::Noise,
                noise_seed: 1234,
                ..Default::default()
            },
        )
        .unwrap();
    run.audio
        .set_granular(
            grain,
            GranularOptions {
                seed: 4567,
                ..granular
            },
        )
        .unwrap();
    run.render(511);
    run.audio.seek_granular(grain, 0.004, 0.002).unwrap();
    run.render(97);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    drop(source);
    assert_eq!(replay(log, &[3, 41, 128]), expected);
}

#[test]
fn command_capture_replay_reconstructs_time_stretch_soundfield_and_initial_bus_effects() {
    let mut config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    config.master.effects.push(DspEffectConfig::Tremolo {
        rate_hz: 3.7,
        depth: 0.8,
    });
    let mut run = Run::configured(config);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                volume: 0.3,
                looping: true,
                start_seconds: 0.002,
                time_stretch: TimeStretchOptions {
                    tempo: 0.7,
                    transpose_semitones: 2.5,
                    quality: TimeStretchQuality::LowLatency,
                },
                ..Default::default()
            },
        )
        .unwrap();
    let samples: Vec<_> = (0..256)
        .flat_map(|index| {
            let tone = (index as f32 * 0.13).sin() * 0.2;
            [tone, tone * 0.2, tone * -0.3, tone * 0.4]
        })
        .collect();
    let soundfield = AudioClip::buffered(samples.into(), 48000, 4, 256, 256.0 / 48000.0);
    run.audio
        .play(
            &soundfield,
            &PlayOptions {
                volume: 0.4,
                looping: true,
                ambisonic: Some(AmbisonicOptions {
                    rotation: glam::Quat::from_rotation_y(0.37),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    run.render(4096);
    run.render(73);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(replay(log, &[11, 307, 1]), run.samples);
}

#[test]
fn command_capture_timeline_stop_seals_admission_and_publishes_inflight_blocks() {
    let timeline = acacia_audio_mixer::command_capture::timeline::Timeline::new(
        1,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let ticket = timeline.claim().unwrap();
    timeline.stop();
    assert!(timeline.claim().is_none());
    assert_eq!(timeline.snapshot().1, 1);
    let block = AudioRecordedRenderBlock {
        mixer: 1,
        render_block: 0,
        render_frame: 0,
        dsp_sample: 0,
        frames: 64,
        max_frames: 64,
        channels: 2,
        sample_rate: 48000,
        paused: false,
    };
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        timeline.finish(ticket, block)
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let (blocks, pending, missed) = timeline.snapshot();
    assert_eq!(blocks, [block]);
    assert_eq!((pending, missed), (0, 0));
}

#[test]
fn command_capture_replay_rejects_incomplete_timeline_and_restores_initial_controls() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_render_blocks: 1,
            ..Default::default()
        })
        .unwrap();
    run.audio
        .play_oscillator(Default::default(), &PlayOptions::default())
        .unwrap();
    run.render(32);
    assert!(
        AudioCommandReplay::new(
            capture.snapshot(),
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
    run.render(32);
    capture.stop();
    assert_eq!(capture.snapshot().status.missed_render_blocks, 1);
    assert!(
        AudioCommandReplay::new(
            capture.snapshot(),
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
    let mut run = Run::new();
    run.audio.set_master_volume(0.5).unwrap();
    run.mixer.apply_command(run.rx.recv().unwrap()).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .play_oscillator(Default::default(), &PlayOptions::default())
        .unwrap();
    run.render(32);
    capture.stop();
    assert_eq!(replay(capture.snapshot(), &[1, 37]), run.samples);
}

#[test]
fn command_capture_replay_validates_imported_boundaries_and_resource_shapes() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio.play(&clip(), &PlayOptions::default()).unwrap();
    run.render(32);
    capture.stop();
    let log = capture.snapshot();
    let mut altered = log.clone();
    altered.render_blocks[0].frames = usize::MAX;
    assert!(AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut altered = log.clone();
    altered.commands[0].sequence = 99;
    assert!(AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut altered = log.clone();
    altered.commands[0].application.as_mut().unwrap().mixer += 1;
    assert!(AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut altered = log.clone();
    altered.commands[0].command = RecordedAudioCommand::MoveEffect {
        target: EffectTarget::Bus(BusId(0)),
        slot: usize::MAX,
        position: 0,
    };
    assert!(AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut altered = log;
    let RecordedAudioCommand::Playback { playback } = &mut altered.commands[0].command else {
        panic!("playback recipe")
    };
    let RecordedSource::Buffer { channels, .. } = &mut playback.source else {
        panic!("buffer recipe")
    };
    *channels = 0;
    assert!(AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_replay_does_not_repair_a_start_rejected_by_the_original_mixer() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::PlayVoice {
            voice_id: VoiceId(0),
            source: acacia_audio_mixer::voice::source::VoiceSource::Buffer,
            clip_data: vec![0.25; 16 * 64].into(),
            clip_sample_rate: 48000,
            clip_channels: 16,
            start: VoiceStart::default(),
        })
        .unwrap();
    run.render(32);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.rejected, 1);
    assert_eq!(log.status.dispatched, 0);
    let mut unavailable = log.clone();
    unavailable.commands[0].command = RecordedAudioCommand::Unavailable {
        command: "transition_group".into(),
    };
    assert!(
        AudioCommandReplay::new(unavailable, &acacia_audio_core::AudioMemory::default()).is_err()
    );
    assert_eq!(
        log.commands[0].disposition,
        AudioCommandDisposition::Rejected
    );
    assert!(run.samples.iter().all(|sample| *sample == 0.0));
    assert_eq!(replay(log, &[5, 11]), run.samples);
}
