//! Effects a game brings: inserted from Rust through `add_custom_effect`,
//! then tuned, bypassed, overridden by snapshots and removed exactly like a
//! built-in effect.

use crate::control::custom_effect_workload::{Harness, MASTER, Scale, override_gain};
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_effects::{
    effects::AudioEffectConfig, effects::AudioEffectKind, effects::AudioEffectParameterInfo,
    effects::AudioEffectProcessor,
};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

struct NamedScale {
    name: String,
    parameters: Vec<AudioEffectParameterInfo>,
    gain: f32,
    dropped: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for NamedScale {
    fn drop(&mut self) {
        self.dropped.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl AudioEffectProcessor for NamedScale {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _: u32,
        _sidechain: Option<acacia_audio_effects::effects::AudioEffectSidechain<'_>>,
    ) {
        for sample in &mut buffer[..frames * channels] {
            *sample *= self.gain;
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: acacia_audio_effects::effects::AudioEffectParameterValue<'_>) -> bool {
        match acacia_audio_effects::effects::clamp_param(&self.parameters, index, value) {
            Some(value) => {
                self.gain = value;
                true
            }
            None => false,
        }
    }
    fn param(&self, index: usize) -> Option<acacia_audio_effects::effects::AudioEffectParameterValue<'_>> {
        ((index == 0).then_some(self.gain)).map(Into::into)
    }
    fn params(&self) -> &[AudioEffectParameterInfo] {
        &self.parameters
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
}

#[test]
fn dynamic_parameter_metadata_remains_owned_after_processor_reclamation() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut h = Harness::new();
    let dropped = Arc::new(AtomicBool::new(false));
    let handle = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| {
            Box::new(NamedScale {
                name: String::from("registered scale"),
                parameters: vec![AudioEffectParameterInfo {
                    name: String::from("registered gain").into(),
                    shape: acacia_audio_effects::effects::AudioEffectParameterShape::Float {
                        min: 0.0,
                        max: 4.0,
                        default: 1.0,
                    },
                }],
                gain: 1.0,
                dropped: Arc::clone(&dropped),
            })
        })
        .unwrap();
    let metadata = Arc::clone(&h.mixer.effect(handle).unwrap().parameters);
    let weak = Arc::downgrade(&metadata);
    h.mixer.set_effect_param(handle, 0, 0.25).unwrap();
    let operations = measure_memory_operations(|| assert_eq!(h.render(), 0.25));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    h.mixer.remove_effect(handle).unwrap();
    let operations = measure_memory_operations(|| assert_eq!(h.render(), 1.0));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(!dropped.load(Ordering::Acquire));
    assert_eq!(h.engine.drain_reclaims(), 1);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(metadata[0].name, "registered gain");
    drop(metadata);
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_custom_effect_is_built_for_the_live_output_and_tuned_like_a_built_in() {
    let mut h = Harness::new();
    let mut built_for = None;
    let slot = h
        .mixer
        .add_custom_effect(MASTER, |frames, channels, rate| {
            built_for = Some((frames, channels, rate));
            Scale::boxed()
        })
        .unwrap();
    assert_eq!(slot, h.mixer.effect_handle(MASTER, 0).unwrap());
    assert_eq!(built_for, Some((512, 1, 1_000)));
    assert_eq!(h.mixer.effect_kind(slot), Some(AudioEffectKind::Custom));
    assert_eq!(h.mixer.effect_count(MASTER).unwrap(), 1);
    let control = h.mixer.effect(slot).unwrap();
    assert_eq!(&control.parameters[..], Scale::PARAMS);
    assert_eq!(control.values.len(), 1);
    assert_eq!(
        control.values[0].borrowed(),
        acacia_audio_effects::effects::AudioEffectParameterValue::Float(1.0)
    );
    assert_eq!(h.render(), 1.0);

    h.mixer.set_effect_param(slot, 0, 0.5).unwrap();
    assert_eq!(h.render(), 0.5);
    h.mixer.set_effect_param(slot, 0, 10.0).unwrap();
    assert_eq!(
        h.mixer
            .effect_param(slot, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(4.0),
        "clamped by the table"
    );
    assert_eq!(h.render(), 4.0);
    assert!(h.mixer.set_effect_param(slot, 1, 1.0).is_err());
    assert!(h.mixer.set_effect_param(slot, 0, f32::NAN).is_err());

    h.mixer.set_effect_bypass(slot, true).unwrap();
    assert_eq!(h.render(), 1.0);
    h.mixer.set_effect_bypass(slot, false).unwrap();
    assert_eq!(h.render(), 4.0);
}

#[test]
fn a_removed_custom_effect_retires_through_the_reclaim_channel() {
    let mut h = Harness::new();
    let slot = h.add_scale();
    h.mixer.set_effect_param(slot, 0, 2.0).unwrap();
    assert_eq!(h.render(), 2.0);

    h.mixer.remove_effect(slot).unwrap();
    assert_eq!(h.render(), 1.0);
    assert!(h.mixer.effect(slot).is_none());
    assert_eq!(h.mixer.effect_count(MASTER).unwrap(), 0);
    assert_eq!(h.engine.drain_reclaims(), 1);
    assert!(h.mixer.remove_effect(slot).is_err());
    let replacement = h.add_scale();
    assert_eq!(replacement.slot(), slot.slot(), "the slot is free again");
    assert_ne!(replacement.generation(), slot.generation());
}

#[test]
fn snapshots_override_a_custom_parameter_from_the_moment_it_is_installed() {
    let mut h = Harness::new();
    let slot = h.add_scale();
    h.mixer.register_snapshot(&override_gain(0.25)).unwrap();
    h.mixer.activate_snapshot("override", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.render(), 0.25);
    h.mixer.set_effect_param(slot, 0, 2.0).unwrap();
    assert_eq!(h.render(), 0.25, "the snapshot holds the parameter");
    assert_eq!(
        h.mixer
            .effect_param(slot, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(2.0)
    );

    // A replacement starts at the override before any snapshot update.
    h.mixer.remove_effect(slot).unwrap();
    let replacement = h.add_scale();
    assert_eq!(replacement.slot(), slot.slot());
    assert_ne!(replacement.generation(), slot.generation());
    assert_eq!(
        h.mixer
            .effect_param(slot, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        None
    );
    assert_eq!(
        h.mixer
            .effect_param(replacement, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(1.0)
    );
    assert_eq!(h.render(), 0.25);

    h.mixer.deactivate_snapshot("override", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.render(), 1.0);
}

#[test]
fn a_full_bus_an_unknown_bus_and_a_mislabelled_effect_are_refused() {
    let mut h = Harness::new();
    let mislabelled = h.mixer.add_custom_effect(MASTER, |_, _, _| {
        Box::new(Scale {
            gain: 1.0,
            kind: AudioEffectKind::Gain,
        })
    });
    assert!(matches!(
        mislabelled,
        Err(AudioError::InvalidParameter {
            reason: "a custom effect must report the Custom kind",
            ..
        })
    ));
    assert!(matches!(
        h.mixer
            .add_custom_effect(AudioBusId::from_raw(99), |_, _, _| Scale::boxed()),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(h.receiver.is_empty());

    // Built-in and custom effects share the free-slot search.
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    for expected in 0..8 {
        let slot = if expected % 2 == 0 {
            h.add_scale()
        } else {
            h.mixer.add_effect(MASTER, &gain).unwrap()
        };
        assert_eq!(slot.slot(), expected);
    }
    let mut built = false;
    let full = h.mixer.add_custom_effect(MASTER, |_, _, _| {
        built = true;
        Scale::boxed()
    });
    assert!(matches!(
        full,
        Err(AudioError::InvalidParameter {
            reason: "bus has no free effect slots",
            ..
        })
    ));
    assert!(!built, "a full bus builds nothing");
}

#[test]
fn installing_rendering_and_retiring_a_custom_effect_never_allocate_or_free() {
    let mut h = Harness::new();
    let slot = h.add_scale();
    let install = h.receiver.try_recv().unwrap();
    h.mixer.remove_effect(slot).unwrap();
    let retire = h.receiver.try_recv().unwrap();
    let mut output = [0.0; 512];
    let operations = measure_memory_operations(|| {
        h.engine.apply_command(install).unwrap();
        h.engine.render(&mut output, 512, 1, 1_000);
        h.engine.apply_command(retire).unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(h.engine.drain_reclaims(), 1);
}

#[test]
fn every_block_times_the_mix_and_each_effect() {
    crate::control::custom_effect_workload::mix_and_effect_costs(false);
}

#[test]
fn an_installed_graph_starts_every_effect_cost_again() {
    crate::control::custom_effect_workload::graph_resets(false);
}
