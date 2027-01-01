use super::*;
use crate::command::{VoiceGroup, VoiceGroupStorageInternal};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioMemory, AudioVoiceId};
use std::sync::Arc;

fn engine() -> MixerEngine {
    MixerEngine::new_from_config(&crate::AudioMixerSettings::default())
}

#[test]
fn a_scheduled_stop_reclaims_one_more_than_a_stop() {
    let engine = engine();
    let stop = AudioCommand::StopVoice {
        voice_id: AudioVoiceId::from_raw(1),
        fade: AudioFade::IMMEDIATE,
    };
    let scheduled = AudioCommand::StopVoiceAt {
        voice_id: AudioVoiceId::from_raw(1),
        at: 0.into(),
        fade: AudioFade::IMMEDIATE,
    };
    assert_eq!(engine.command_reclaims(&stop), 2);
    assert_eq!(engine.command_reclaims(&scheduled), 3);
}

#[test]
fn a_group_start_reclaims_its_table_and_two_per_member() {
    let memory = AudioMemory::default();
    let group = AudioCommand::PlayGroup(VoiceGroup {
        commands: vec![None, None].into_boxed_slice(),
        start: Arc::new(acacia_audio_voice::voice::group::GroupStart::new([], &memory).unwrap()),
        _storage: VoiceGroup::reserve(2, &memory).unwrap(),
    });
    assert_eq!(engine().command_reclaims(&group), 5);
}
