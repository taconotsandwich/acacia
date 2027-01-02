use crate::config::{AudioBusConfig, AudioMixerSettings};
use crate::mixer::MixerEngine;
use crate::{AudioCommand, VoiceStart};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioSpeakerLayout, AudioVoiceId};
use acacia_audio_spatial::reverb_snapshot::{RecordedAudioRoomSend3D, RecordedAudioSendPayload};
use acacia_audio_spatial::{MAX_REVERB_BUSES, RecordedAudioReverbZones, SpatialParams};
use acacia_audio_voice::voice::source::VoiceSource;
use glam::Vec3;
use std::sync::Arc;

/// A looping voice at the origin on a near-silent dry bus, with a room around
/// it that sends everything to the Room bus and fades that send in over 8 ms.
#[test]
fn a_room_send_fades_in_on_the_dsp_clock() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::mono()),
        sample_rate: 1_000,
        buffer_size: 8,
        physical_voices: 2,
        virtual_voices: 4,
        buses: vec![
            AudioBusConfig {
                name: "Dry".into(),
                id: Some(41),
                volume_db: -80.0,
                ..Default::default()
            },
            AudioBusConfig {
                name: "Room".into(),
                id: Some(9),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 512]),
            clip_sample_rate: 1_000,
            clip_channels: 1,
            start: VoiceStart {
                looping: true,
                bus: AudioBusId::from_raw(41),
                spatial: Some(SpatialParams {
                    position: Vec3::ZERO,
                    ..Default::default()
                }),
                ..Default::default()
            },
        })
        .unwrap();
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(9));
    let zones = RecordedAudioReverbZones {
        buses,
        rooms_3d: vec![RecordedAudioRoomSend3D {
            priority: 0,
            geometry: serde_json::from_str(r#"{"Sphere":{"translation":[0.0,0.0,0.0],"radius":5.0}}"#).unwrap(),
            send: Some(RecordedAudioSendPayload {
                bus: AudioBusId::from_raw(9),
                layers: u32::MAX,
                listener_mask: 0xFF,
                weight: 1.0,
                blend_distance: 0.0,
                level: 1.0,
                fade_seconds: 0.008,
            }),
        }],
        ..Default::default()
    }
    .into_prepared()
    .unwrap();
    engine
        .apply_command(AudioCommand::SetReverbSends(Box::new(zones)))
        .unwrap();
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1_000);
    assert_eq!(output, [0.125, 0.25, 0.375, 0.5]);
}
