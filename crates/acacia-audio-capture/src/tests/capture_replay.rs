//! A capture taken in front of a live mixer replays to the samples that
//! mixer rendered, and a replay refuses a log it cannot reproduce before it
//! renders anything.

use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::CurveShape;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use std::sync::Arc;

use acacia_audio_analysis::LoudnessAnalyzer;
use acacia_audio_capture_api::{
    AudioCheckpointStatus, AudioCommandCaptureLog, AudioCommandCaptureOptions, CommandRecorder,
};
use acacia_audio_clock::{AudioFade, AudioScheduledTime};
use acacia_audio_core::{
    AudioBusId, AudioChannelMixMatrix, AudioError, AudioMemory, AudioSpeakerLayout, AudioVoiceId, PreparedMixMatrix,
};
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_mixer::{AudioCommand, AudioMixerSettings};
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::voice::source::VoiceSource;

use crate::host::Rehost;
use crate::{AudioCommandCapture, AudioCommandReplay, CaptureSlot, MixerCaptureDocument, RecordedAudioCommand};

type Log = AudioCommandCaptureLog<MixerCaptureDocument>;

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    }
}

/// A stereo mixer rendering on the test thread, with a capture slot in
/// front of its queue the way the runtime puts one.
struct Live {
    memory: AudioMemory,
    mixer: MixerEngine,
    slot: Arc<CaptureSlot>,
    samples: Vec<f32>,
}

impl Live {
    fn new() -> Self {
        let memory = AudioMemory::default();
        let mixer = MixerEngine::new_with_diagnostics(&config(), Default::default(), &memory).unwrap();
        Self {
            memory,
            mixer,
            slot: Arc::default(),
            samples: Vec::new(),
        }
    }

    /// Start a capture. The mixer takes the checkpoint before its next block,
    /// and only the samples rendered from then on are kept.
    fn capture(&mut self) -> AudioCommandCapture {
        let mut begin = None;
        let capture = self
            .slot
            .start(
                AudioCommandCaptureOptions::default(),
                &config(),
                &self.memory,
                self.mixer.clock.current_samples(),
                0,
                |command| {
                    begin = Some(command);
                    Ok(())
                },
            )
            .unwrap();
        self.mixer
            .apply_command(begin.expect("a capture sends its checkpoint"))
            .unwrap();
        self.samples.clear();
        capture
    }

    #[allow(clippy::result_large_err)] // The recorder's queue hands a refused command back by value.
    fn send(&mut self, command: AudioCommand) {
        let mixer = &mut self.mixer;
        let sample = mixer.clock.current_samples();
        self.slot
            .submit(command, sample, &mut |command| mixer.apply_command(command))
            .unwrap();
    }

    fn render(&mut self, frames: usize) {
        let mut block = vec![0.0; frames * 2];
        self.mixer.render(&mut block, frames, 2, 48_000);
        self.mixer.clock.advance(frames as u64);
        self.mixer.drain_reclaims();
        self.samples.extend(block);
    }
}

fn tone() -> Arc<[f32]> {
    (0..480).map(|frame| (frame % 48) as f32 / 48.0 - 0.5).collect()
}

fn play(id: u32, start: VoiceStart) -> AudioCommand {
    AudioCommand::PlayVoice {
        voice_id: AudioVoiceId::from_raw(id),
        source: VoiceSource::Buffer,
        clip_data: tone(),
        clip_sample_rate: 48_000,
        clip_channels: 1,
        start,
    }
}

fn looping(volume: f32) -> VoiceStart {
    VoiceStart {
        looping: true,
        volume,
        ..Default::default()
    }
}

fn finish(capture: AudioCommandCapture) -> Log {
    capture.stop();
    capture.snapshot()
}

fn replay(log: Log) -> Vec<f32> {
    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    let mut output = [0.0; 2 * 37];
    while !replay.is_finished() {
        let frames = replay.render(&mut output).unwrap();
        assert!(frames > 0 || replay.is_finished());
        samples.extend_from_slice(&output[..frames * 2]);
    }
    assert_eq!(replay.position_frames(), replay.total_frames());
    samples
}

fn refusal(log: Log) -> &'static str {
    match AudioCommandReplay::new(log, &AudioMemory::default()) {
        Err(AudioError::InvalidParameter { reason, .. }) => reason,
        Err(error) => panic!("the replay failed for another reason: {error:?}"),
        Ok(_) => panic!("the replay accepted the log"),
    }
}

/// A voice already playing, then a volume change and a new voice in later
/// blocks than the checkpoint's.
fn session() -> (Log, Vec<f32>) {
    let mut live = Live::new();
    live.send(play(1, looping(0.5)));
    live.render(100);
    let capture = live.capture();
    live.render(64);
    live.send(AudioCommand::SetMasterVolume { volume: 0.25 });
    live.render(80);
    live.send(play(2, looping(1.0)));
    live.render(64);
    (finish(capture), live.samples)
}

#[test]
fn a_stopped_capture_replays_what_the_mixer_rendered() {
    let (log, rendered) = session();
    assert!(!log.status.recording);
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.commands.len(), 2);
    assert_eq!(log.render_blocks.len(), 3);
    assert!(rendered.iter().any(|sample| *sample != 0.0));
    assert_eq!(replay(log), rendered);
}

#[test]
fn a_voice_start_keeps_its_channel_matrix_through_the_replay() {
    let mut live = Live::new();
    let capture = live.capture();
    let left = AudioChannelMixMatrix::new(1, 2, vec![1.0, 0.0]).unwrap();
    live.send(play(
        1,
        VoiceStart {
            mix_matrix: Some(PreparedMixMatrix::new(left, &live.memory).unwrap()),
            ..looping(1.0)
        },
    ));
    live.render(128);
    let log = finish(capture);
    let rendered = live.samples;
    assert!(rendered.chunks(2).any(|frame| frame[0] != 0.0));
    assert!(rendered.chunks(2).all(|frame| frame[1] == 0.0));
    assert_eq!(replay(log), rendered);
}

#[test]
fn a_bus_analyzer_running_at_the_checkpoint_comes_back_with_its_history() {
    let mut live = Live::new();
    let layout = AudioSpeakerLayout::for_channels(2).unwrap();
    let loudness = LoudnessAnalyzer::new(48_000, &layout, Some(&live.memory)).unwrap();
    live.send(AudioCommand::SetBusAnalyzer {
        bus: AudioBusId::MASTER,
        slot: 1,
        analyzer: Some(Box::new(loudness)),
    });
    live.send(play(1, looping(0.5)));
    live.render(96);
    let capture = live.capture();
    live.render(64);
    let log = finish(capture);
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    let checkpoint = log.checkpoint.as_ref().unwrap();
    let analyzers: Vec<_> = checkpoint.analyzers().collect();
    assert_eq!(analyzers.len(), 1);
    assert!(analyzers[0].history.as_ref().is_some_and(|history| !history.is_empty()));
    assert!(live.samples.iter().any(|sample| *sample != 0.0));
    assert_eq!(replay(log), live.samples);
}

#[test]
fn a_log_moved_to_another_control_host_keeps_every_command() {
    let (log, rendered) = session();
    let moved = log.rehost::<MixerHost>();
    assert_eq!(moved.commands.len(), 2);
    assert_eq!(replay(moved), rendered);
}

#[test]
fn a_replay_has_no_recording_or_pcm_reader_for_an_unknown_analyzer() {
    let (log, _) = session();
    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).unwrap();
    assert!(replay.pcm_status(7).is_none());
    assert!(matches!(
        replay.take_recording(7),
        Err(AudioError::InvalidParameter {
            reason: "recordings can be taken after replay finishes",
            ..
        })
    ));
}

#[test]
fn a_log_from_a_changed_runtime_is_refused() {
    let (mut log, _) = session();
    log.status.runtime_changed = true;
    assert_eq!(refusal(log), "recording is incomplete or still active");
}

#[test]
fn a_log_whose_rate_differs_from_its_configuration_is_refused() {
    let (mut log, _) = session();
    log.config.sample_rate = 44_100;
    assert_eq!(refusal(log), "recorded render format exceeds replay limits");
}

#[test]
fn a_configured_buffer_of_the_largest_block_still_replays() {
    let (mut log, rendered) = session();
    log.config.buffer_size = 8192;
    assert_eq!(replay(log), rendered);
}

#[test]
fn an_analyzer_command_for_a_slot_past_the_bus_slots_is_refused_up_front() {
    let mut live = Live::new();
    let capture = live.capture();
    live.send(AudioCommand::SetBusAnalyzer {
        bus: AudioBusId::MASTER,
        slot: 0,
        analyzer: None,
    });
    live.render(64);
    let mut log = finish(capture);
    let RecordedAudioCommand::Analyzer { command } = &mut log.commands[0].command else {
        panic!("a bus analyzer command records as an analyzer command");
    };
    command.slot = acacia_audio_analysis::MAX_BUS_ANALYZERS;
    assert_eq!(refusal(log), "invalid analyzer slot");
}

#[test]
fn a_scheduled_stop_with_a_negative_fade_is_refused_up_front() {
    let mut live = Live::new();
    live.send(play(1, looping(0.5)));
    let capture = live.capture();
    live.send(AudioCommand::StopVoiceAt {
        voice_id: AudioVoiceId::from_raw(1),
        at: AudioScheduledTime::DspSample(96),
        fade: AudioFade {
            seconds: 0.001,
            shape: CurveShape::Linear,
        },
    });
    live.render(128);
    let mut log = finish(capture);
    let replayable = log.clone();
    let RecordedAudioCommand::Timed { command } = &mut log.commands[0].command else {
        panic!("a scheduled stop records as a timed command");
    };
    let crate::RecordedTimedCommand::StopVoiceAt { fade, .. } = command.as_mut() else {
        panic!("the timed command is the scheduled stop");
    };
    fade.seconds = -1.0;
    assert_eq!(refusal(log), "invalid scheduled fade");
    assert!(live.samples.iter().any(|sample| *sample != 0.0));
    assert_eq!(replay(replayable), live.samples);
}

#[test]
fn a_bus_graph_recorded_past_the_highest_rate_is_refused() {
    let (log, _) = session();
    let mut graph = log.checkpoint.unwrap().graph;
    graph.validate().unwrap();
    graph.config.sample_rate = 500_000;
    assert!(matches!(
        graph.validate(),
        Err(AudioError::InvalidParameter {
            reason: "invalid recorded bus graph format",
            ..
        })
    ));
}

#[test]
fn a_bus_graph_whose_master_lost_its_name_is_not_captured() {
    let mut live = Live::new();
    assert!(crate::bus_graph::BorrowedBusGraph::capture(&live.mixer.graph).is_some());
    live.mixer.graph.buses[0].name = "Renamed".into();
    assert!(crate::bus_graph::BorrowedBusGraph::capture(&live.mixer.graph).is_none());
}

#[test]
fn a_graph_voice_recorded_without_its_graph_history_is_refused() {
    use acacia_audio_source_graph::AudioGraphPin;
    use acacia_audio_source_graph::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};

    let (log, _) = session();
    let mut voice = log
        .checkpoint
        .unwrap()
        .active
        .into_iter()
        .flatten()
        .next()
        .expect("the voice playing at the checkpoint")
        .voice;
    voice.validate(48_000).unwrap();
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: Default::default(),
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    voice.playback.source = crate::RecordedSource::Graph {
        graph: Box::new(crate::RecordedGraph {
            id: 9,
            definition,
            options: Default::default(),
            sample_rate: 48_000,
            clips: Default::default(),
            clip_nodes: Vec::new(),
            history: None,
        }),
        replacement: None,
    };
    assert!(matches!(
        voice.validate(48_000),
        Err(AudioError::InvalidParameter {
            reason: "recorded source does not contain the required playback state",
            ..
        })
    ));
}

#[test]
fn a_stream_playing_at_the_checkpoint_replays_from_its_recorded_reads() {
    use acacia_audio_core::PreparedResampleHistory;
    use acacia_audio_voice::voice::stream::streaming_voice_with_latency;

    let mut live = Live::new();
    let (mut producer, consumer) = streaming_voice_with_latency(48_000, 1, 20).unwrap();
    let pcm: Vec<f32> = (0..600).map(|frame| (frame as f32 * 0.14).sin() * 0.3).collect();
    producer.write_interleaved(&pcm);
    producer.prime();
    producer.finish();
    live.send(AudioCommand::PlayStream {
        voice_id: AudioVoiceId::from_raw(3),
        stream: consumer,
        release: None,
        start: VoiceStart {
            resample_history: PreparedResampleHistory::new(1, &live.memory).unwrap(),
            ..Default::default()
        },
    });
    live.render(64);
    let capture = live.capture();
    live.render(256);
    let log = finish(capture);
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert!(live.samples.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(replay(log), live.samples);
}

#[test]
fn a_graph_replacement_pending_at_the_checkpoint_still_takes_over() {
    use acacia_audio_mixer::graph_runtime::instantiate_source_graph;
    use acacia_audio_source_graph::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
    use acacia_audio_source_graph::engine::GraphRendererControlInternal;
    use acacia_audio_source_graph::engine::replacement::{
        GraphReplacement, GraphReplacementInternal, GraphVoice, GraphVoiceInternal,
    };
    use acacia_audio_source_graph::{AudioGraphPin, AudioSourceGraph};
    use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

    fn tone(memory: &AudioMemory, frequency: f64) -> AudioSourceGraph {
        let mut definition = AudioSourceGraphDefinition::<MixerHost>::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Oscillator {
                    options: AudioOscillatorOptions {
                        frequency,
                        ..Default::default()
                    },
                },
            )
            .output("audio", AudioGraphPin::new(1, "audio"));
        definition
            .prepare(memory, None, 48_000, Default::default(), |_| None)
            .unwrap()
    }

    let mut live = Live::new();
    let mut old =
        GraphVoice::new(instantiate_source_graph(&tone(&live.memory, 220.0), None, &live.memory).unwrap()).unwrap();
    let _ = old.take_control();
    live.send(AudioCommand::PlaySourceGraph {
        voice_id: AudioVoiceId::from_raw(5),
        graph: old,
        start: VoiceStart::default(),
    });
    live.render(64);
    let mut new = instantiate_source_graph(&tone(&live.memory, 660.0), None, &live.memory).unwrap();
    let _ = new.take_control();
    live.send(AudioCommand::ReplaceSourceGraph {
        voice_id: AudioVoiceId::from_raw(5),
        replacement: GraphReplacement::new(
            new,
            200,
            AudioFade {
                seconds: 64.0 / 48_000.0,
                shape: CurveShape::Linear,
            },
        )
        .unwrap(),
    });
    live.render(32);
    let capture = live.capture();
    live.render(400);
    let log = finish(capture);
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    let pending = log.checkpoint.as_ref().unwrap().active.iter().flatten().any(|voice| {
        matches!(
            &voice.voice.playback.source,
            crate::RecordedSource::Graph {
                replacement: Some(_),
                ..
            }
        )
    });
    assert!(pending);
    assert!(live.samples.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(replay(log), live.samples);
}
