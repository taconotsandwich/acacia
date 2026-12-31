use super::*;
use crate::test_effect::TypedEffect;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn effect() -> TypedEffect {
    let mut effect = TypedEffect::new();
    effect.parameters[0].name = Cow::Owned("owned gain name".into());
    effect.parameters[3].shape = AudioEffectParameterShape::Data {
        max_bytes: 16,
        default: Cow::Owned(vec![2; 16]),
    };
    effect
}

#[test]
fn effect_control_accounts_for_arrays_owned_descriptors_and_shared_parameter_values() {
    let memory = AudioMemory::default();
    memory.set_limit(None, u64::MAX).unwrap();
    let effect = effect();
    let mut control = None;
    let operations = measure_memory_operations(|| {
        control = Some(EffectControl::from_effect(&effect, &memory).unwrap());
    });
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(reserved, operations.allocated_bytes);
    assert_eq!(operations.deallocated_bytes, 0);
    let control = control.unwrap();
    let parameters = Arc::clone(&control.parameters);
    let data = control.values[3].clone();
    drop(control);
    let shared = memory.usage(None).reserved_bytes;
    assert!(shared > 0 && shared < reserved);
    assert_eq!(parameters[0].name, "owned gain name");
    assert_eq!(
        acacia_audio_effects::engine::default_value(&parameters[3]),
        AudioEffectParameterValue::from(&[2; 16][..])
    );
    assert_eq!(data.borrowed(), AudioEffectParameterValue::from(&[1][..]));
    let observer = memory.clone();
    drop(memory);
    drop(parameters);
    assert!(observer.usage(None).reserved_bytes > 0);
    drop(data);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}

#[test]
fn effect_control_refuses_before_allocating_and_releases_partial_preparation() {
    let memory = AudioMemory::default();
    let effect = effect();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            EffectControl::from_effect(&effect, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations.allocations, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let control = EffectControl::from_effect(&effect, &memory).unwrap();
    let needed = memory.usage(None).reserved_bytes;
    drop(control);
    for allowance in [1, needed / 2, needed - 1] {
        memory.set_limit(None, allowance).unwrap();
        assert!(matches!(
            EffectControl::from_effect(&effect, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(None, needed).unwrap();
    let control = EffectControl::from_effect(&effect, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, needed);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "convolution")]
#[test]
fn effect_load_errors_admit_text_before_formatting_and_release_replaced_details() {
    let memory = AudioMemory::default();
    let mut control = EffectControl::from_effect(&effect(), &memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let error = AudioError::Decode("故障".repeat(1024));
    let expected = error.to_string();
    memory.set_limit(None, baseline + expected.len() as u64).unwrap();
    let operations = measure_memory_operations(|| control.set_load_error(&error));
    assert_eq!(operations.allocated_bytes, expected.len() as u64);
    assert_eq!(
        control.load_state,
        AudioEffectLoadState::Failed(expected.clone().into())
    );
    assert_eq!(memory.usage(None).reserved_bytes, baseline + expected.len() as u64);
    let operations = measure_memory_operations(|| control.set_load_error(&error));
    assert_eq!(operations.allocations, 0);
    let AudioEffectLoadState::Failed(Cow::Borrowed(text)) = &control.load_state else {
        panic!("the failure is not borrowed: {:?}", control.load_state);
    };
    assert!(text.contains("memory budget"), "{text}");
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    control.set_load_error(&error);
    control.set_load_state(AudioEffectLoadState::Ready);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
