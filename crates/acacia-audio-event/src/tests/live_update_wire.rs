use crate::*;
use acacia_audio_clock::Fade;
use acacia_audio_clock::SendTap;
use acacia_audio_core::{BusId, VcaId, VoiceId};

use acacia_audio_clock::{EffectHandle, EffectTarget, Quantization};
use acacia_audio_core::AudioEventId;
use acacia_audio_device::{
    AudioMixer, AudioState, source_graph::SourceGraphDefinition, source_graph::SourceGraphNodeKind,
};
use acacia_audio_effects::{dsp::DspEffectConfig, dsp::DspValue};
use acacia_audio_mixer::{
    config::AudioConfig, source_graph::GraphPin, source_graph::SourceGraphOptions,
};

#[test]
fn live_update_wire_fixture_covers_edits_and_responses_for_managed_clients() {
    use AudioLiveEdit::*;
    let effect = EffectHandle {
        target: EffectTarget::Voice(VoiceId(7)),
        slot: 1,
        generation: u64::MAX,
    };
    let fade = Fade::s_curve(0.5);
    let mut graph = SourceGraphDefinition::default();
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
        .output("audio", GraphPin::new(1, "audio"));
    let edits = vec![
        MasterVolume { volume: 0.5 },
        ClockPause { paused: true },
        VoiceVolume {
            voice: VoiceId(7),
            volume: 0.5,
            fade,
        },
        VoiceRate {
            voice: VoiceId(7),
            playback_rate: 2.0,
        },
        VoicePan {
            voice: VoiceId(7),
            pan: -0.5,
        },
        VoicePause {
            voice: VoiceId(7),
            paused: true,
        },
        VoiceStop {
            voice: VoiceId(7),
            fade,
        },
        VoiceSeek {
            voice: VoiceId(7),
            seconds: 0.5,
        },
        VoiceLoop {
            voice: VoiceId(7),
            looping: true,
        },
        VoiceKeyOff { voice: VoiceId(7) },
        BusVolume {
            bus: BusId(0),
            volume: 0.5,
            fade,
        },
        BusMute {
            bus: BusId(0),
            muted: true,
        },
        BusSolo {
            bus: BusId(0),
            soloed: true,
        },
        BusPause {
            bus: BusId(0),
            paused: true,
        },
        BusSend {
            source: BusId(0),
            target: BusId(1),
            level: 0.5,
            tap: SendTap::PreFader,
        },
        VcaVolume {
            vca: VcaId(2),
            volume: 0.5,
            fade,
        },
        EffectParameter {
            effect,
            index: 0,
            value: DspValue::Float(0.5),
        },
        EffectParameter {
            effect,
            index: 1,
            value: DspValue::Integer(3),
        },
        EffectParameter {
            effect,
            index: 2,
            value: DspValue::Boolean(true),
        },
        EffectParameter {
            effect,
            index: 3,
            value: DspValue::Data(vec![8, 9].into()),
        },
        EffectBypass {
            effect,
            bypass: true,
        },
        EffectMove {
            effect,
            position: 2,
        },
        EffectRemove { effect },
        EffectAdd {
            target: EffectTarget::Bus(BusId(0)),
            config: DspEffectConfig::Gain { gain_db: -6.0 },
        },
        EventStart {
            event: AudioEventId(5),
            quantization: Quantization::NextBeatMultiple(3),
        },
        EventStop {
            event: AudioEventId(5),
            fade,
        },
        EventVolume {
            event: AudioEventId(5),
            volume: 0.5,
        },
        EventRate {
            event: AudioEventId(5),
            playback_rate: 2.0,
        },
        EventPause {
            event: AudioEventId(5),
            paused: true,
        },
        EventSeek {
            event: AudioEventId(5),
            seconds: 0.5,
        },
        EventKeyOff {
            event: AudioEventId(5),
        },
        EventParameter {
            event: AudioEventId(5),
            name: "mood".into(),
            value: 0.5,
        },
        EventLabel {
            event: AudioEventId(5),
            name: "mood".into(),
            label: "café".into(),
        },
        GlobalParameter {
            name: "mood".into(),
            value: 0.5,
        },
        Tempo { bpm: 120.0 },
        GraphValue {
            voice: VoiceId(7),
            graph_id: u64::MAX - 2,
            name: "value".into(),
            value: acacia_audio_mixer::source_graph::GraphValue::Float(0.5),
            at: u64::MAX,
        },
        GraphValue {
            voice: VoiceId(7),
            graph_id: u64::MAX - 2,
            name: "value".into(),
            value: acacia_audio_mixer::source_graph::GraphValue::Integer(3),
            at: u64::MAX,
        },
        GraphValue {
            voice: VoiceId(7),
            graph_id: u64::MAX - 2,
            name: "value".into(),
            value: acacia_audio_mixer::source_graph::GraphValue::Boolean(true),
            at: u64::MAX,
        },
        GraphTrigger {
            voice: VoiceId(7),
            graph_id: u64::MAX - 2,
            name: "trigger".into(),
            at: u64::MAX,
        },
        GraphDefinition {
            voice: VoiceId(7),
            graph_id: u64::MAX - 2,
            definition: Box::new(graph),
            options: SourceGraphOptions::default(),
            at: u64::MAX,
            fade,
        },
    ];
    let requests: Vec<_> = edits
        .into_iter()
        .map(|edit| AudioLiveRequest {
            id: u64::MAX,
            token: "12345678901234567890123456789012".into(),
            command: AudioLiveCommand::Edit {
                runtime: u64::MAX - 1,
                edit,
            },
        })
        .collect();
    for request in &requests {
        let bytes = serde_json::to_vec(request).unwrap();
        let decoded: AudioLiveRequest = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&decoded).unwrap(), bytes);
    }
    let config = AudioConfig::default();
    let (tx, _rx) = crossbeam_channel::bounded(32);
    let audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(&audio, &config).unwrap();
    let responses: Vec<_> = [
        AudioLiveOutcome::Snapshot {
            snapshot: Box::new(AudioInspection::capture(&audio, &mixer, None, None)),
        },
        AudioLiveOutcome::Applied {
            result: AudioLiveEditResult::Accepted,
        },
        AudioLiveOutcome::Applied {
            result: AudioLiveEditResult::Effect { handle: effect },
        },
        AudioLiveOutcome::Error {
            code: AudioLiveErrorCode::Unauthorized,
            message: "authentication failed".into(),
        },
        AudioLiveOutcome::Error {
            code: AudioLiveErrorCode::StaleRuntime,
            message: "inspect again".into(),
        },
        AudioLiveOutcome::Error {
            code: AudioLiveErrorCode::InvalidRequest,
            message: "invalid value".into(),
        },
        AudioLiveOutcome::Error {
            code: AudioLiveErrorCode::QueueFull,
            message: "queue full".into(),
        },
    ]
    .into_iter()
    .map(|outcome| AudioLiveResponse {
        id: u64::MAX,
        runtime: u64::MAX - 1,
        outcome,
    })
    .collect();
    let fixture = serde_json::json!({"requests": requests, "responses": responses});
    if let Ok(path) = std::env::var("ACACIA_UPDATE_AUDIO_LIVE_FIXTURE") {
        std::fs::write(path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    } else {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dotnet/Acacia/Engine/Tests/Fixtures/audio-live-update.json");
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(stored, fixture);
    }
}
