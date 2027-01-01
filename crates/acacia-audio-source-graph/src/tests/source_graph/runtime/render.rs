use super::*;
use crate::capture::{GraphInputApplication, GraphInputDisposition, RecordedGraphInput, ReplayGraphInputs};
use crate::engine::replacement::{GraphReplacement, GraphReplacementInternal, GraphVoice, GraphVoiceInternal};
use crate::playback::SourceGraphInternal as _;
use crate::{AudioGraphPin, AudioSourceGraphOptions};
use acacia_audio_capture_api::ReplayFailure;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_voice::voice::granular::AudioGranularOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

const RATE: u32 = 48_000;

fn instantiate(graph: &AudioSourceGraphDefinition, rate: u32) -> Box<GraphRenderer> {
    let grains = Arc::new(AudioClip::buffered(
        (0..4_800)
            .map(|frame| (frame as f32 * 0.05).sin() * 0.5)
            .collect::<Arc<[f32]>>(),
        RATE,
        1,
        4_800,
        0.1,
    ));
    let memory = AudioMemory::default();
    graph
        .prepare(&memory, None, rate, AudioSourceGraphOptions::default(), |name| {
            (name == "grains").then(|| grains.clone())
        })
        .unwrap()
        .instantiate(&memory, |_, _, _, _| unreachable!("no clip nodes"))
        .unwrap()
}

fn oscillator() -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: AudioOscillatorOptions::default(),
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    graph
}

/// The oscillator through a gain node whose gain pin reads node 3's output.
fn gained(gain: SourceGraphNodeKind) -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: AudioOscillatorOptions::default(),
            },
        )
        .node(2, SourceGraphNodeKind::Gain { channels: 1, gain: 1.0 })
        .node(3, gain)
        .connect(AudioGraphPin::new(1, "audio"), AudioGraphPin::new(2, "audio"))
        .connect(AudioGraphPin::new(3, "out"), AudioGraphPin::new(2, "gain"))
        .output("audio", AudioGraphPin::new(2, "audio"));
    graph
}

fn input(default: f32) -> SourceGraphNodeKind {
    SourceGraphNodeKind::Input {
        name: "gain".into(),
        signal: AudioGraphSignal::Float,
        default: Some(AudioGraphValue::Float(default)),
    }
}

fn granular() -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Granular {
                clip: "grains".into(),
                options: AudioGranularOptions::default(),
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    graph
}

fn render(renderer: &mut GraphRenderer, frames: std::ops::Range<u64>, channel: usize) -> Vec<f32> {
    let mut output = vec![0.0; renderer.channels()];
    frames
        .map(|frame| {
            renderer.sample(frame, 1.0, &mut output);
            output[channel]
        })
        .collect()
}

fn scaled(gain: f32) -> Vec<f32> {
    let reference = render(&mut instantiate(&oscillator(), RATE), 0..64, 0);
    let peak = reference.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    assert!(peak > 0.1, "{peak}");
    reference.iter().map(|sample| sample * gain).collect()
}

#[test]
fn a_divide_node_drives_a_gain_with_its_quotient() {
    let mut graph = gained(SourceGraphNodeKind::Math {
        operation: GraphMath::Divide,
    });
    graph
        .node(
            4,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Float(6.0),
            },
        )
        .node(
            5,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Float(3.0),
            },
        )
        .connect(AudioGraphPin::new(4, "out"), AudioGraphPin::new(3, "a"))
        .connect(AudioGraphPin::new(5, "out"), AudioGraphPin::new(3, "b"));
    assert_eq!(render(&mut instantiate(&graph, RATE), 0..64, 0), scaled(2.0));
}

#[test]
fn a_value_input_holds_its_default_on_every_sample() {
    let mut renderer = instantiate(&gained(input(0.5)), RATE);
    assert_eq!(render(&mut renderer, 0..64, 0), scaled(0.5));
}

#[test]
fn a_replayed_input_lands_on_its_recorded_sample() {
    let memory = AudioMemory::default();
    let mut renderer = instantiate(&gained(input(0.0)), RATE);
    let record = RecordedGraphInput {
        sequence: 0,
        id: 1,
        graph_id: renderer.id(),
        input: 0,
        at: 4,
        value: Some(AudioGraphValue::Float(1.0)),
        submitted_dsp_sample: 0,
        disposition: GraphInputDisposition::Applied,
        application: Some(GraphInputApplication {
            sample_index: 4,
            dsp_sample: 4,
            order: 0,
        }),
    };
    let failed = ReplayFailure::new(&memory).unwrap();
    let recorded = DspBuffer::try_from_fn(1, &memory, |_| Ok(record.clone())).unwrap();
    let replay = ReplayGraphInputs::new(recorded, Arc::clone(&failed), &memory).unwrap();
    GraphRendererCaptureInternal::install_replay(renderer.as_mut(), replay);
    let mut expected = scaled(1.0);
    expected[..4].fill(0.0);
    assert_eq!(render(&mut renderer, 0..64, 0), expected);
    assert!(!failed.failed());
}

#[test]
fn a_granular_graph_is_stereo_keeps_its_clip_and_resumes_from_a_snapshot() {
    let mut renderer = instantiate(&granular(), RATE);
    assert_eq!(renderer.channels(), 2);
    assert_eq!(renderer.recording_assets().clips_len(), 1);
    assert!(renderer.recording_assets().clip("grains").is_some());
    let opening = render(&mut renderer, 0..512, 0);
    assert!(opening.iter().any(|sample| *sample != 0.0));

    let size = renderer.snapshot_size().unwrap();
    let mut bytes = Vec::new();
    assert_eq!(renderer.write_snapshot(&mut bytes).unwrap(), size);
    assert_eq!(bytes.len(), size);
    let mut resumed = instantiate(&granular(), RATE);
    resumed.load_snapshot(&bytes).unwrap();
    for channel in 0..2 {
        let frames = 512 + 256 * channel as u64..768 + 256 * channel as u64;
        assert_eq!(
            render(&mut resumed, frames.clone(), channel),
            render(&mut renderer, frames, channel)
        );
    }
}

#[test]
fn a_replacement_must_match_the_voice_rate_and_channels() {
    let mut voice = GraphVoice::new(instantiate(&oscillator(), RATE)).unwrap();
    let replacement = |graph: AudioSourceGraphDefinition, rate| {
        let mut renderer = instantiate(&graph, rate);
        drop(GraphRendererControlInternal::take_control(renderer.as_mut()));
        GraphReplacement::new(renderer, 0, acacia_audio_clock::AudioFade::IMMEDIATE).unwrap()
    };
    assert!(voice.replace(replacement(granular(), RATE)).is_err());
    assert!(voice.replace(replacement(oscillator(), 44_100)).is_err());
    assert!(voice.replace(replacement(oscillator(), RATE)).is_ok());
}

/// The granular node through a half gain, mixed with the same signal three
/// frames late.
fn echoed() -> AudioSourceGraphDefinition {
    let mut graph = granular();
    graph.outputs.clear();
    graph
        .node(2, SourceGraphNodeKind::Gain { channels: 2, gain: 0.5 })
        .node(
            3,
            SourceGraphNodeKind::Delay {
                signal: AudioGraphSignal::Audio { channels: 2 },
                frames: 3,
            },
        )
        .node(4, SourceGraphNodeKind::Mix { channels: 2, inputs: 2 })
        .connect(AudioGraphPin::new(1, "audio"), AudioGraphPin::new(2, "audio"))
        .connect(AudioGraphPin::new(2, "audio"), AudioGraphPin::new(3, "in"))
        .connect(AudioGraphPin::new(2, "audio"), AudioGraphPin::new(4, "in_0"))
        .connect(AudioGraphPin::new(3, "out"), AudioGraphPin::new(4, "in_1"))
        .output("audio", AudioGraphPin::new(4, "audio"));
    graph
}

#[test]
fn a_stereo_mix_sums_each_channel_of_this_sample_and_leaves_the_rest_silent() {
    let mut source = instantiate(&granular(), RATE);
    let dry: Vec<_> = (0..512)
        .map(|frame| {
            let mut output = [0.0; 2];
            source.sample(frame, 1.0, &mut output);
            output
        })
        .collect();
    assert!(dry.iter().any(|frame| frame[0] != 0.0 || frame[1] != 0.0));
    let mut renderer = instantiate(&echoed(), RATE);
    for (index, now) in dry.iter().enumerate() {
        let late = index
            .checked_sub(3)
            .map_or([0.0; 2], |index| [dry[index][0], dry[index][1]]);
        let mut frame = [f32::NAN; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let (ended, underruns) = renderer.sample(index as u64, 1.0, &mut frame);
        for channel in 0..2 {
            let expected = 0.0 + now[channel] * 0.5 + late[channel] * 0.5;
            assert_eq!(
                frame[channel].to_bits(),
                expected.to_bits(),
                "frame {index} channel {channel}"
            );
        }
        assert!(frame[2..].iter().all(|sample| sample.to_bits() == 0), "frame {index}");
        assert_eq!((ended, underruns), (false, 0));
    }
}
