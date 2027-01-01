use crate::*;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVcaId, AudioVoiceId};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;

use acacia_audio_clock::{AudioEffect, AudioEffectTargetKind, Quantization};
use acacia_audio_core::AudioEventId;
use acacia_audio_device::{
    AudioMixer, AudioState, source_graph::AudioSourceGraphDefinition, source_graph::SourceGraphNodeKind,
};
use acacia_audio_effects::{effects::AudioEffectConfig, effects::AudioEffectParameterValue};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_source_graph::{AudioGraphPin, AudioSourceGraphOptions};

#[test]
fn live_update_wire_fixture_covers_edits_and_responses_for_managed_clients() {
    use AudioLiveEdit::*;
    let effect = AudioEffect::from_parts(AudioEffectTargetKind::Voice(AudioVoiceId::from_raw(7)), 1, u64::MAX);
    let fade = AudioFade::s_curve(0.5);
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "bank:1/café".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let edits = vec![
        MasterVolume { volume: 0.5 },
        ClockPause { paused: true },
        VoiceVolume {
            voice: AudioVoiceId::from_raw(7),
            volume: 0.5,
            fade,
        },
        VoiceRate {
            voice: AudioVoiceId::from_raw(7),
            playback_rate: 2.0,
        },
        VoicePan {
            voice: AudioVoiceId::from_raw(7),
            pan: -0.5,
        },
        VoicePause {
            voice: AudioVoiceId::from_raw(7),
            paused: true,
        },
        VoiceStop {
            voice: AudioVoiceId::from_raw(7),
            fade,
        },
        VoiceSeek {
            voice: AudioVoiceId::from_raw(7),
            seconds: 0.5,
        },
        VoiceLoop {
            voice: AudioVoiceId::from_raw(7),
            looping: true,
        },
        VoiceKeyOff {
            voice: AudioVoiceId::from_raw(7),
        },
        BusVolume {
            bus: AudioBusId::MASTER,
            volume: 0.5,
            fade,
        },
        BusMute {
            bus: AudioBusId::MASTER,
            muted: true,
        },
        BusSolo {
            bus: AudioBusId::MASTER,
            soloed: true,
        },
        BusPause {
            bus: AudioBusId::MASTER,
            paused: true,
        },
        BusSend {
            source: AudioBusId::MASTER,
            target: AudioBusId::from_raw(1),
            level: 0.5,
            tap: AudioSendTap::PreFader,
        },
        VcaVolume {
            vca: AudioVcaId::from_raw(2),
            volume: 0.5,
            fade,
        },
        EffectParameter {
            effect,
            index: 0,
            value: AudioEffectParameterValue::Float(0.5),
        },
        EffectParameter {
            effect,
            index: 1,
            value: AudioEffectParameterValue::Integer(3),
        },
        EffectParameter {
            effect,
            index: 2,
            value: AudioEffectParameterValue::Boolean(true),
        },
        EffectParameter {
            effect,
            index: 3,
            value: AudioEffectParameterValue::Data(vec![8, 9].into()),
        },
        EffectBypass { effect, bypass: true },
        EffectMove { effect, position: 2 },
        EffectRemove { effect },
        EffectAdd {
            target: AudioEffectTargetKind::Bus(AudioBusId::MASTER),
            config: AudioEffectConfig::Gain { gain_db: -6.0 },
        },
        EventStart {
            event: AudioEventId::from_raw(5),
            quantization: Quantization::NextBeatMultiple(3),
        },
        EventStop {
            event: AudioEventId::from_raw(5),
            fade,
        },
        EventVolume {
            event: AudioEventId::from_raw(5),
            volume: 0.5,
        },
        EventRate {
            event: AudioEventId::from_raw(5),
            playback_rate: 2.0,
        },
        EventPause {
            event: AudioEventId::from_raw(5),
            paused: true,
        },
        EventSeek {
            event: AudioEventId::from_raw(5),
            seconds: 0.5,
        },
        EventKeyOff {
            event: AudioEventId::from_raw(5),
        },
        EventParameter {
            event: AudioEventId::from_raw(5),
            name: "mood".into(),
            value: 0.5,
        },
        EventLabel {
            event: AudioEventId::from_raw(5),
            name: "mood".into(),
            label: "café".into(),
        },
        GlobalParameter {
            name: "mood".into(),
            value: 0.5,
        },
        Tempo { bpm: 120.0 },
        GraphValue {
            voice: AudioVoiceId::from_raw(7),
            graph_id: u64::MAX - 2,
            name: "value".into(),
            value: acacia_audio_source_graph::AudioGraphValue::Float(0.5),
            at: u64::MAX,
        },
        GraphValue {
            voice: AudioVoiceId::from_raw(7),
            graph_id: u64::MAX - 2,
            name: "value".into(),
            value: acacia_audio_source_graph::AudioGraphValue::Integer(3),
            at: u64::MAX,
        },
        GraphValue {
            voice: AudioVoiceId::from_raw(7),
            graph_id: u64::MAX - 2,
            name: "value".into(),
            value: acacia_audio_source_graph::AudioGraphValue::Boolean(true),
            at: u64::MAX,
        },
        GraphTrigger {
            voice: AudioVoiceId::from_raw(7),
            graph_id: u64::MAX - 2,
            name: "trigger".into(),
            at: u64::MAX,
        },
        GraphDefinition {
            voice: AudioVoiceId::from_raw(7),
            graph_id: u64::MAX - 2,
            definition: Box::new(graph),
            options: AudioSourceGraphOptions::default(),
            at: u64::MAX,
            fade,
        },
    ];
    let edits: Vec<AudioLiveEdit> = edits;
    for edit in &edits {
        let bytes = encode_audio_edit(edit).unwrap();
        let decoded: AudioLiveEdit = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(encode_audio_edit(&decoded).unwrap(), bytes);
        let scoped = encode_scoped_audio_edit(u64::MAX - 1, edit).unwrap();
        let decoded_scoped: ScopedAudioEdit = serde_json::from_slice(&scoped).unwrap();
        assert_eq!(decoded_scoped.runtime, u64::MAX - 1);
    }
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(32);
    let audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let snapshot = AudioInspection::capture(&audio, &mixer, None, None);
    let results = vec![
        AudioLiveEditResult::Accepted,
        AudioLiveEditResult::Effect { handle: effect },
    ];
    let fixture = serde_json::json!({
        "edits": edits,
        "snapshot": snapshot,
        "results": results,
    });
    if let Ok(path) = std::env::var("ACACIA_UPDATE_AUDIO_LIVE_FIXTURE") {
        std::fs::write(path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    } else {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dotnet/Acacia/Engine/Tests/Fixtures/audio-live-update.json");
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(stored, fixture);
    }
}
