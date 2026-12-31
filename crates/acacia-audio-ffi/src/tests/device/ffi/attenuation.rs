use super::super::options::{ResolvedPlayOptions, resolve_play_options};
use super::*;
use acacia_audio_mixer::components::AudioSourceSettings;
use acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn options(mode: u8) -> FfiAudioPlayOptions {
    FfiAudioPlayOptions {
        flags: PLAY_OPT_ATTENUATION,
        attenuation_mode: mode,
        attenuation_min_distance: 1.0,
        attenuation_max_distance: 20.0,
        ..Default::default()
    }
}

/// Resolves `ffi` with `curve` beside it and nothing else.
fn play(
    ffi: Option<&FfiAudioPlayOptions>,
    curve: &[FfiAudioAttenuationPoint],
    defaults: Option<&AudioSourceSettings>,
    memory: &AudioMemory,
) -> Result<ResolvedPlayOptions, AudioError> {
    resolve_play_options(
        ffi,
        &[],
        None,
        &[],
        Default::default(),
        None,
        None,
        curve,
        defaults.map(Into::into),
        true,
        memory,
    )
}

#[test]
fn custom_curve_is_validated_and_admitted_before_copying_then_retained_through_play_preparation() {
    let memory = AudioMemory::default();
    let mut points = [
        FfiAudioAttenuationPoint {
            distance: 1.0,
            gain: 1.0,
        },
        FfiAudioAttenuationPoint {
            distance: 11.0,
            gain: 0.25,
        },
    ];
    let ffi = options(4);
    memory.set_limit(None, 15).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            play(Some(&ffi), &points, None, &memory),
            Err(AudioError::MemoryBudget { requested: 16, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, 16).unwrap();
    let mut resolved = None;
    let operations = measure_memory_operations(|| {
        resolved = Some(play(Some(&ffi), &points, None, &memory).unwrap());
    });
    assert_eq!(operations.allocated_bytes, 16);
    assert_eq!(memory.usage(None).reserved_bytes, 16);
    points.fill(FfiAudioAttenuationPoint {
        distance: f32::NAN,
        gain: f32::NAN,
    });
    let resolved = resolved.unwrap();
    let curve = &resolved.attenuation.as_ref().unwrap().model;
    assert_eq!(
        acacia_audio_spatial::engine::attenuation_gain(curve, 6.0, 1.0, 20.0),
        0.625
    );
    assert_eq!(
        acacia_audio_spatial::engine::attenuation_gain(curve, 20.0, 1.0, 20.0),
        0.25
    );
    drop(resolved);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn malformed_custom_curves_fail_before_allocation_and_builtin_override_skips_default_copy() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let ffi = options(4);
    for pairs in [
        [(1.0, 1.0), (1.0, 0.0)],
        [(2.0, 1.0), (1.0, 0.0)],
        [(-1.0, 1.0), (1.0, 0.0)],
        [(f32::NAN, 1.0), (1.0, 0.0)],
        [(1.0, 1.0), (f32::INFINITY, 0.0)],
        [(1.0, -0.1), (2.0, 0.0)],
        [(1.0, 1.1), (2.0, 0.0)],
        [(1.0, f32::NAN), (2.0, 0.0)],
    ] {
        let points = pairs.map(|(distance, gain)| FfiAudioAttenuationPoint { distance, gain });
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                play(Some(&ffi), &points, None, &memory),
                Err(AudioError::InvalidParameter { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    }
    let defaults = AudioSourceSettings {
        attenuation_model: AudioAttenuationMode::Custom {
            curve: vec![(1.0, 1.0).into()],
        },
        ..Default::default()
    };
    assert!(matches!(
        play(None, &[], Some(&defaults), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    for mode in 0..=4 {
        let ffi = options(mode);
        let operations = measure_memory_operations(|| {
            assert!(play(Some(&ffi), &[], Some(&defaults), &memory).is_ok());
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    }
    let point = [FfiAudioAttenuationPoint {
        distance: 1.0,
        gain: 1.0,
    }];
    assert!(play(Some(&options(0)), &point, None, &memory).is_err());
    assert!(play(Some(&options(255)), &[], None, &memory).is_err());
    for count in [1, 4097, u32::MAX] {
        // SAFETY: a null pointer and counts above the cap are rejected before
        // anything is read.
        assert!(unsafe { super::curve(std::ptr::null(), count) }.is_err());
    }
}
