use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_mixer::{command::AudioCommand, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_mixer_control::test_effect::TypedEffect;

#[test]
fn effect_data_budget_refusal_preserves_bus_and_voice_values_without_copying() {
    let (mut h, mut audio) = harness(AudioSpeakerLayout::mono());
    let bus = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1_000, 1, 4, 0.004);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let voice_effect = audio
        .add_custom_effect(voice, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.drain();
    let memory = audio.memory();
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let baseline = memory.usage(category).reserved_bytes;
        memory.set_limit(category, baseline).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                h.mixer.set_effect_param(bus, 3, &[2; 16][..]),
                Err(AudioError::MemoryBudget { available: 0, .. })
            ));
            assert!(matches!(
                audio.set_effect_param(voice_effect, 3, &[2; 16][..]),
                Err(AudioError::MemoryBudget { available: 0, .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(memory.usage(category).reserved_bytes, baseline);
        assert!(h.receiver.is_empty());
        assert_eq!(h.mixer.effect_param(bus, 3), Some((&[1][..]).into()));
        assert_eq!(audio.effect_param(voice_effect, 3), Some((&[1][..]).into()));
        memory.set_limit(category, u64::MAX).unwrap();
    }
    audio.set_effect_param(voice_effect, 3, &[3][..]).unwrap();
    h.mixer.set_effect_param(bus, 3, &[4][..]).unwrap();
    assert_eq!(audio.effect_param(voice_effect, 3), Some((&[3][..]).into()));
    assert_eq!(h.mixer.effect_param(bus, 3), Some((&[4][..]).into()));
}

#[test]
fn effect_data_has_one_admitted_copy_shared_through_command_reclamation() {
    let (mut h, audio) = harness(AudioSpeakerLayout::mono());
    let effect = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.drain();
    let memory = audio.memory();
    let original = h.mixer.effect(effect).unwrap().values[3].clone();
    let baseline = memory.usage(None).reserved_bytes;
    let mut bytes = [3; 16];
    let operations = measure_memory_operations(|| h.mixer.set_effect_param(effect, 3, bytes.as_slice()).unwrap());
    let charged = memory.usage(None).reserved_bytes - baseline;
    assert_eq!(charged, operations.allocated_bytes);
    assert_eq!(operations.allocations, 2, "one payload and its shared owner");
    bytes.fill(0);
    let command = h.receiver.try_recv().unwrap();
    let AudioCommand::SetBusEffectParam { value, .. } = &command else {
        panic!("data update")
    };
    let AudioEffectParameterValue::Data(queued) = value.borrowed() else {
        panic!("data")
    };
    let AudioEffectParameterValue::Data(control) = h.mixer.effect_param(effect, 3).unwrap() else {
        panic!("data")
    };
    assert_eq!(queued.as_ptr(), control.as_ptr());
    assert_eq!(queued.as_ref(), &[3; 16]);
    h.mixer.remove_effect(effect).unwrap();
    let remaining = memory.usage(None).reserved_bytes;
    assert!(remaining >= charged);
    let operations = measure_memory_operations(|| h.engine.apply_command(command).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, remaining);
    assert_eq!(h.engine.drain_reclaims(), 1);
    assert_eq!(memory.usage(None).reserved_bytes, remaining - charged);
    drop(original);
}

#[test]
fn rejected_effect_data_queue_updates_release_new_storage() {
    let (mut h, audio) = harness(AudioSpeakerLayout::mono());
    let effect = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.drain();
    for _ in 0..32 {
        h.mixer.set_effect_param(effect, 0, 0.5).unwrap();
    }
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    assert!(matches!(
        h.mixer.set_effect_param(effect, 3, &[7; 16][..]),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(h.mixer.effect_param(effect, 3), Some((&[1][..]).into()));
}

#[test]
fn prepared_parameter_clones_keep_the_owner_and_reject_before_copying() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let input = [9; 1024];
    let value = AudioEffectParameterValue::from(input.as_slice());
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            acacia_audio_effects::PreparedAudioEffectParameterValue::new(&value, &memory),
            Err(AudioError::MemoryBudget { .. })
        ))
    });
    assert_eq!(operations.allocations, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let mut prepared = None;
    let operations = measure_memory_operations(|| {
        prepared = Some(acacia_audio_effects::PreparedAudioEffectParameterValue::new(&value, &memory).unwrap())
    });
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(reserved, operations.allocated_bytes);
    let prepared = prepared.unwrap();
    let mut copied = None;
    let operations = measure_memory_operations(|| copied = Some(prepared.clone()));
    assert_eq!(operations, MemoryOperations::default());
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    let observer = memory.clone();
    drop(memory);
    assert_eq!(copied.as_ref().unwrap().borrowed(), value);
    drop(copied);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}
