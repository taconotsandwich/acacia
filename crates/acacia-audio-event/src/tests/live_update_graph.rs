use acacia_audio_core::AudioMemory;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::source_graph::GraphPin;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::source_graph::SourceGraph;
use acacia_audio_mixer::source_graph::SourceGraphOptions;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_voice::voice::monitor::PlaybackState;

use super::*;

fn graph(memory: &AudioMemory, sample: f32) -> SourceGraph {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "gain".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Input {
                name: "play".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .connect(GraphPin::new(1, "audio"), GraphPin::new(3, "audio"))
        .connect(GraphPin::new(2, "out"), GraphPin::new(3, "gain"))
        .connect(GraphPin::new(4, "out"), GraphPin::new(1, "play"))
        .output("audio", GraphPin::new(3, "audio"));
    let clip = std::sync::Arc::new(AudioClip::buffered(
        vec![sample; 16].into(),
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    ));
    definition
        .prepare(
            memory,
            None,
            48_000,
            SourceGraphOptions {
                tail_seconds: 0.0,
                ..Default::default()
            },
            |_| Some(clip.clone()),
        )
        .unwrap()
}

fn identity(context: &AudioLiveContext<'_>, voice: VoiceId) -> u64 {
    AudioInspection::capture(context.audio, context.mixer, None, None)
        .voices
        .into_iter()
        .find(|item| item.id == voice)
        .unwrap()
        .graph_id
        .unwrap()
}

fn set_gain(
    context: &mut AudioLiveContext<'_>,
    voice: VoiceId,
    graph_id: u64,
    gain: f32,
) -> Result<AudioLiveEditResult, AudioError> {
    AudioLiveEdit::GraphValue {
        voice,
        graph_id,
        name: "gain".into(),
        value: GraphValue::Float(gain),
        at: 0,
    }
    .apply(context)
}

#[test]
fn graph_edits_reject_replaced_identity_and_follow_rejection_back_to_active_controls() {
    let config = AudioConfig {
        mix_layout: Some(SpeakerLayout::mono()),
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(&audio, &config).unwrap();
    let mut renderer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let old = graph(&audio.memory(), 0.125);
    let new = graph(&audio.memory(), 0.5);
    let voice = audio.play(&old, &PlayOptions::default()).unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    let original = identity(&context, voice);
    assert!(matches!(
        context.audio.replace_graph(voice, &new, 0, Fade::NONE),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(identity(&context, voice), original);
    renderer.apply_command(rx.recv().unwrap()).unwrap();
    context
        .audio
        .replace_graph(voice, &new, 0, Fade::NONE)
        .unwrap();
    let replacement = identity(&context, voice);
    assert_ne!(replacement, original);
    assert!(set_gain(&mut context, voice, original, 0.0).is_err());
    assert!(
        AudioLiveEdit::GraphTrigger {
            voice,
            graph_id: original,
            name: "play".into(),
            at: 0,
        }
        .apply(&mut context)
        .is_err()
    );
    set_gain(&mut context, voice, replacement, 0.5).unwrap();
    renderer.apply_command(rx.recv().unwrap()).unwrap();
    let mut output = [0.0; 4];
    renderer.render(&mut output, 4, 1, 48_000);
    renderer.advance_clock(4);
    assert_eq!(output, [0.25; 4]);
    assert_eq!(identity(&context, voice), replacement);
    context
        .audio
        .replace_graph(voice, &old, 0, Fade::NONE)
        .unwrap();
    let refused = identity(&context, voice);
    assert_ne!(refused, replacement);
    let command = rx.recv().unwrap();
    command.report_retired(PlaybackState::Rejected, 4);
    drop(command);
    assert_eq!(identity(&context, voice), replacement);
    assert!(set_gain(&mut context, voice, refused, 1.0).is_err());
    set_gain(&mut context, voice, replacement, 0.25).unwrap();
    renderer.render(&mut output, 4, 1, 48_000);
    assert_eq!(output, [0.125; 4]);
}

#[test]
fn graph_definition_edit_prepares_bank_assets_and_preserves_audio_on_refusal() {
    let config = AudioConfig {
        mix_layout: Some(SpeakerLayout::mono()),
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(&audio, &config).unwrap();
    let mut renderer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let memory = audio.memory();
    let old = graph(&memory, 0.125);
    let banks = audio.banks().clone();
    let bank = banks.create("live").unwrap();
    banks
        .insert(
            bank,
            "tone",
            AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(AudioClip::buffered(
                    vec![0.5; 16].into(),
                    48_000,
                    1,
                    16,
                    16.0 / 48_000.0,
                )),
            ),
        )
        .unwrap();
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: format!("bank:{}/tone", bank.0),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    let voice = audio.play(&old, &PlayOptions::default()).unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    let original = identity(&context, voice);
    let edit = AudioLiveEdit::GraphDefinition {
        voice,
        graph_id: original,
        definition: Box::new(definition.clone()),
        options: SourceGraphOptions {
            tail_seconds: 0.0,
            ..Default::default()
        },
        at: 4,
        fade: Fade::NONE,
    };
    let retained = memory.usage(None).reserved_bytes;
    assert!(matches!(
        edit.apply(&mut context),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(identity(&context, voice), original);
    renderer.apply_command(rx.recv().unwrap()).unwrap();
    memory.set_limit(None, retained).unwrap();
    assert!(matches!(
        edit.apply(&mut context),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    let mut missing = edit.clone();
    if let AudioLiveEdit::GraphDefinition { definition, .. } = &mut missing
        && let SourceGraphNodeKind::Clip { clip, .. } = &mut definition.nodes[0].kind
    {
        *clip = "missing".into();
    }
    assert!(matches!(
        missing.apply(&mut context),
        Err(AudioError::InvalidGraph(_))
    ));
    assert_eq!(identity(&context, voice), original);
    assert!(rx.is_empty());
    let mut session = AudioLiveSession::new(TOKEN.into()).unwrap();
    let runtime = inspect(&mut session, &mut context);
    let bytes = serde_json::to_vec(&request(AudioLiveCommand::Edit {
        runtime,
        edit: edit.clone(),
    }))
    .unwrap();
    let response: AudioLiveResponse =
        serde_json::from_slice(&session.process(&bytes, &mut context).unwrap()).unwrap();
    assert!(matches!(response.outcome, AudioLiveOutcome::Applied { .. }));
    drop(session);
    banks.unload(bank).unwrap();
    let replacement = identity(&context, voice);
    assert_ne!(replacement, original);
    renderer.apply_command(rx.recv().unwrap()).unwrap();
    let mut output = [0.0; 4];
    renderer.render(&mut output, 4, 1, 48_000);
    renderer.advance_clock(4);
    assert_eq!(output, [0.125; 4]);
    renderer.render(&mut output, 4, 1, 48_000);
    assert_eq!(output, [0.5; 4]);
    assert_eq!(identity(&context, voice), replacement);
    assert!(matches!(
        edit.apply(&mut context),
        Err(AudioError::InvalidParameter {
            name: "live update graph",
            ..
        })
    ));
    assert!(rx.is_empty());
}
