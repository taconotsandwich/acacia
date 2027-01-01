use super::*;
use crate::ffi_types::FfiAudioEffectParameter;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_voice::voice::preset::AudioEffectPreset;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_audio_voice::voice::preset::EffectDefinition;
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

/// Checks and copies `raw` with `memory`.
///
/// # Safety
///
/// The contract of [`PresetInput::new`] for this call.
unsafe fn resolve(raw: &FfiAudioPreset, memory: &AudioMemory) -> Result<(AudioPreset, MemoryReservation), AudioError> {
    // SAFETY: the caller upholds the contract of `PresetInput::new`.
    unsafe { PresetInput::new(raw) }.and_then(|preset| preset.resolve(memory))
}

fn raw(effects: &[FfiAudioEffectPreset]) -> FfiAudioPreset {
    FfiAudioPreset {
        effects: effects.as_ptr(),
        effect_count: effects.len() as u32,
        sends: std::ptr::null(),
        send_count: 0,
        modulators: std::ptr::null(),
        modulator_count: 0,
    }
}

#[test]
fn typed_preset_resolution_admits_all_copies_before_allocation() {
    let memory = AudioMemory::default();
    let name = b"custom";
    let data = [2, 7, 9];
    let parameters = [FfiAudioEffectParameter {
        index: 3,
        value: FfiAudioEffectParameterValueView {
            kind: 3,
            data: data.as_ptr(),
            data_len: data.len() as u32,
            ..empty_value()
        },
    }];
    let effects = [FfiAudioEffectPreset {
        kind: AudioEffectKind::Custom as u8,
        processor: name.as_ptr(),
        processor_length: name.len() as u32,
        parameters: parameters.as_ptr(),
        parameter_count: 1,
        ..empty_effect()
    }];
    let raw = raw(&effects);
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            // SAFETY: `raw` borrows arrays that outlive this call.
            unsafe { resolve(&raw, &memory) },
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(None, u64::MAX).unwrap();
    // SAFETY: `raw` borrows arrays that outlive this call.
    let (preset, storage) = unsafe { resolve(&raw, &memory) }.unwrap();
    let expected = size_of::<AudioEffectPreset>()
        + size_of::<(usize, AudioEffectParameterValue<'static>)>()
        + name.len()
        + data.len();
    assert_eq!(memory.usage(None).reserved_bytes, baseline + expected as u64);
    assert_eq!(
        preset.effects[0].parameters[0].1,
        AudioEffectParameterValue::Data(Cow::Borrowed(&data))
    );
    drop(preset);
    drop(storage);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn initial_playback_owns_typed_preset_copies_and_their_reservation() {
    let memory = AudioMemory::default();
    let mut name = *b"custom";
    let mut data = [2, 7];
    let parameters = [FfiAudioEffectParameter {
        index: 3,
        value: FfiAudioEffectParameterValueView {
            kind: 3,
            data: data.as_ptr(),
            data_len: data.len() as u32,
            ..empty_value()
        },
    }];
    let effects = [FfiAudioEffectPreset {
        kind: AudioEffectKind::Custom as u8,
        processor: name.as_ptr(),
        processor_length: name.len() as u32,
        parameters: parameters.as_ptr(),
        parameter_count: 1,
        ..empty_effect()
    }];
    let raw = raw(&effects);
    let baseline = memory.usage(None).reserved_bytes;
    // SAFETY: `raw` borrows arrays that stay unchanged while `input` lives.
    let input = unsafe { PresetInput::new(&raw) }.unwrap();
    let resolved = crate::device::options::resolve_play_options(
        None,
        &[],
        Some(input),
        &[],
        Default::default(),
        None,
        None,
        &[],
        None,
        false,
        &memory,
    )
    .unwrap();
    name.fill(b'x');
    data.fill(0);
    let preset = resolved.preset.as_ref().unwrap();
    assert_eq!(
        preset.effects[0].effect,
        EffectDefinition::Registered {
            processor: "custom".into()
        }
    );
    assert_eq!(
        preset.effects[0].parameters[0].1,
        AudioEffectParameterValue::Data(Cow::Borrowed(&[2, 7]))
    );
    assert!(memory.usage(None).reserved_bytes > baseline);
    drop(resolved);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn invalid_preset_payloads_reject_without_copying_or_admission() {
    let memory = AudioMemory::default();
    let baseline = memory.usage(None);
    for value in [
        FfiAudioEffectParameterValueView {
            kind: 0,
            float_value: f32::NAN,
            ..empty_value()
        },
        FfiAudioEffectParameterValueView {
            kind: 2,
            bool_value: 2,
            ..empty_value()
        },
        FfiAudioEffectParameterValueView {
            kind: 3,
            data: std::ptr::NonNull::<u8>::dangling().as_ptr(),
            data_len: MAX_AUDIO_EFFECT_DATA_BYTES as u32 + 1,
            ..empty_value()
        },
        FfiAudioEffectParameterValueView {
            kind: 3,
            data_len: 1,
            ..empty_value()
        },
        FfiAudioEffectParameterValueView {
            kind: 99,
            ..empty_value()
        },
    ] {
        let parameters = [FfiAudioEffectParameter { index: 0, value }];
        let effects = [FfiAudioEffectPreset {
            kind: AudioEffectKind::Custom as u8,
            processor: b"custom".as_ptr(),
            processor_length: 6,
            parameters: parameters.as_ptr(),
            parameter_count: 1,
            ..empty_effect()
        }];
        let raw = raw(&effects);
        let operations = measure_memory_operations(|| {
            // SAFETY: every nonempty array `raw` declares is readable; the
            // oversized and null data cases are refused before reading.
            assert!(unsafe { resolve(&raw, &memory) }.is_err());
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None), baseline);
    }
}

fn empty_value() -> FfiAudioEffectParameterValueView {
    FfiAudioEffectParameterValueView {
        kind: 0,
        float_value: 0.0,
        int_value: 0,
        bool_value: 0,
        data: std::ptr::null(),
        data_len: 0,
    }
}

fn empty_effect() -> FfiAudioEffectPreset {
    FfiAudioEffectPreset {
        parameters: std::ptr::null(),
        impulse: std::ptr::null(),
        processor: std::ptr::null(),
        processor_length: 0,
        parameter_count: 0,
        impulse_length: 0,
        kind: 0,
        bypass: 0,
        has_sidechain: 0,
        sidechain: 0,
    }
}

#[test]
fn preset_array_boundaries_reject_before_reading_and_allow_empty_null_buffers() {
    let memory = AudioMemory::default();
    let empty = raw(&[]);
    // SAFETY: an empty preset declares no arrays to read.
    let (preset, storage) = unsafe { resolve(&empty, &memory) }.unwrap();
    assert!(preset.effects.is_empty() && preset.sends.is_empty() && preset.modulators.is_empty());
    drop((preset, storage));
    let mut input = raw(&[]);
    input.effects = std::ptr::null();
    input.effect_count = 1;
    let operations = measure_memory_operations(|| {
        // SAFETY: a null array with a nonzero count is refused before reading.
        assert!(unsafe { resolve(&input, &memory) }.is_err());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    input.effects = std::ptr::NonNull::<FfiAudioEffectPreset>::dangling().as_ptr();
    input.effect_count = 9;
    // SAFETY: a count above the limit is refused before reading.
    assert!(unsafe { resolve(&input, &memory) }.is_err());
    let mut effect = empty_effect();
    effect.kind = AudioEffectKind::Gain as u8;
    effect.parameters = std::ptr::NonNull::<FfiAudioEffectParameter>::dangling().as_ptr();
    effect.parameter_count = 65;
    let input = raw(std::slice::from_ref(&effect));
    // SAFETY: a parameter count above the limit is refused before reading.
    assert!(unsafe { resolve(&input, &memory) }.is_err());
    effect.parameters = std::ptr::null();
    effect.parameter_count = 1;
    let input = raw(std::slice::from_ref(&effect));
    // SAFETY: a null parameter array with a nonzero count is refused before
    // reading.
    assert!(unsafe { resolve(&input, &memory) }.is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn mixed_presets_preserve_typed_values_send_taps_and_modulator_slots() {
    use crate::ffi_types::FfiAudioVoiceSend;
    let memory = AudioMemory::default();
    let parameters = [
        FfiAudioEffectParameter {
            index: 0,
            value: FfiAudioEffectParameterValueView {
                float_value: -6.0,
                ..empty_value()
            },
        },
        FfiAudioEffectParameter {
            index: 1,
            value: FfiAudioEffectParameterValueView {
                kind: 1,
                int_value: 3,
                ..empty_value()
            },
        },
        FfiAudioEffectParameter {
            index: 2,
            value: FfiAudioEffectParameterValueView {
                kind: 2,
                bool_value: 1,
                ..empty_value()
            },
        },
    ];
    let effects = [
        FfiAudioEffectPreset {
            kind: AudioEffectKind::Gain as u8,
            bypass: 1,
            parameters: parameters.as_ptr(),
            parameter_count: 1,
            ..empty_effect()
        },
        FfiAudioEffectPreset {
            kind: AudioEffectKind::Custom as u8,
            processor: b"typed".as_ptr(),
            processor_length: 5,
            parameters: parameters[1..].as_ptr(),
            parameter_count: 2,
            ..empty_effect()
        },
    ];
    let mut sends = [
        FfiAudioVoiceSend {
            bus: 7,
            level: 0.5,
            pre_fader: 1,
        },
        FfiAudioVoiceSend {
            bus: 8,
            level: 0.25,
            pre_fader: 0,
        },
    ];
    let modulation = acacia_audio_voice::voice::modulation::AudioModulator::Random {
        min: 0.25,
        max: 0.75,
        rate_hz: 2.0,
        seed: 17,
        target: acacia_audio_voice::voice::modulation::AudioModulationTarget::Volume,
        combination: acacia_audio_voice::voice::modulation::AudioModulationCombination::Multiply,
    };
    let mut modulators = [
        crate::device::modulation::encode(None),
        crate::device::modulation::encode(Some(modulation)),
    ];
    let mut input = FfiAudioPreset {
        sends: sends.as_ptr(),
        send_count: 2,
        modulators: modulators.as_ptr(),
        modulator_count: 2,
        ..raw(&effects)
    };
    // SAFETY: every array outlives the call with its declared count.
    let (preset, storage) = unsafe { resolve(&input, &memory) }.unwrap();
    assert_eq!(preset.effects[0].effect.kind(), AudioEffectKind::Gain);
    assert!(preset.effects[0].bypass);
    assert_eq!(
        preset.effects[0].parameters,
        [(0, AudioEffectParameterValue::Float(-6.0))]
    );
    assert_eq!(
        preset.effects[1].parameters,
        [
            (1, AudioEffectParameterValue::Integer(3)),
            (2, AudioEffectParameterValue::Boolean(true))
        ]
    );
    assert!(!preset.effects[1].bypass);
    assert_eq!(
        preset.sends,
        [
            VoiceSend {
                bus: acacia_audio_core::AudioBusId::from_raw(7),
                level: 0.5,
                tap: AudioSendTap::PreFader
            },
            VoiceSend {
                bus: acacia_audio_core::AudioBusId::from_raw(8),
                level: 0.25,
                tap: AudioSendTap::PostFader
            },
        ]
    );
    assert_eq!(preset.modulators, [None, Some(modulation)]);
    drop((preset, storage));
    for (level, pre_fader) in [(f32::NAN, 0), (-1.0, 0), (0.5, 2)] {
        sends[0].level = level;
        sends[0].pre_fader = pre_fader;
        input.sends = sends.as_ptr();
        // SAFETY: every array outlives the call with its declared count.
        assert!(unsafe { resolve(&input, &memory) }.is_err());
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    sends[0].level = 0.5;
    sends[0].pre_fader = 1;
    modulators[1].kind = 255;
    input.sends = sends.as_ptr();
    input.modulators = modulators.as_ptr();
    // SAFETY: every array outlives the call with its declared count.
    assert!(unsafe { resolve(&input, &memory) }.is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
