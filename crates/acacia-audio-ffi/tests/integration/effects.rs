use acacia_audio::{
    AudioBusId, AudioCommand, AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioMixer,
    AudioMixerSettings, engine::AudioState,
};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::conversions::IntoFfi;
use acacia_audio_ffi::ffi_types::{FfiAudioBusCpuCost, FfiAudioCpuCost, FfiAudioEffectHandle};
use acacia_audio_ffi::*;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{kept, param};

#[path = "effect_order.rs"]
mod order;
#[path = "effects_sidechain.rs"]
mod sidechain;

/// What an effect output holds before an export writes it.
const UNSET: FfiAudioEffectHandle = FfiAudioEffectHandle {
    generation: 0,
    target_id: 0,
    slot: 100,
    target_kind: 0,
};

#[test]
fn voice_effect_handles_dispatch_controls_and_reject_other_targets() {
    use acacia_audio::{AudioClip, AudioPlayOptions};
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(tx, &config);
    let clip = AudioClip::buffered(std::sync::Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
    let voice = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(audio.into_audio());
    let blank = FfiAudioEffectHandle { slot: 0, ..UNSET };
    let effect = enter_world(&mut world, |_| {
        let (status, effect) = kept(blank, |out| {
            acacia_audio_voice_add_effect(voice.raw(), AudioEffectKind::Gain as u8, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(effect.target_kind, 1);
        assert_eq!(effect.target_id, voice.raw());
        assert_eq!(acacia_audio_voice_get_effect_count(voice.raw()), 1);
        assert_eq!(acacia_audio_bus_get_effect_count(0), 0);
        assert_eq!(
            acacia_audio_effect_set_param(effect, param(AudioEffectKind::Gain, 0), -6.0206),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_effect_get_param(effect, param(AudioEffectKind::Gain, 0)),
            -6.0206
        );
        assert_eq!(acacia_audio_effect_get_kind(effect), AudioEffectKind::Gain as i32);
        assert_eq!(acacia_audio_effect_get_load_state(effect), 0);
        assert_eq!(
            kept(u64::MAX, |out| acacia_audio_effect_get_latency_frames(effect, out)),
            (StatusCode::Ok, 0)
        );
        assert_eq!(
            kept(u64::MAX, |out| acacia_audio_voice_get_effect_latency_frames(
                voice.raw(),
                out
            )),
            (StatusCode::Ok, 0)
        );
        assert_eq!(acacia_audio_effect_set_bypass(effect, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_effect_get_bypass(effect), 1);
        assert_eq!(acacia_audio_effect_set_bypass(effect, 0), StatusCode::Ok);
        let wrong = FfiAudioEffectHandle {
            target_kind: 0,
            target_id: 0,
            ..effect
        };
        assert_eq!(acacia_audio_effect_remove(wrong), StatusCode::InvalidArgument);
        assert_eq!(
            kept(wrong, |out| acacia_audio_voice_get_effect(voice.raw(), 0, out)),
            (StatusCode::Ok, effect)
        );
        effect
    })
    .expect("no world is bound");

    assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayVoice { voice_id, .. } if voice_id == voice));
    assert!(matches!(rx.recv().unwrap(), AudioCommand::SetVoiceEffect { voice_id, slot: 0, .. } if voice_id == voice));
    assert!(
        matches!(rx.recv().unwrap(), AudioCommand::SetVoiceEffectParam { voice_id, index: 0, value, .. } if voice_id == voice && value.borrowed() == (-6.0206).into())
    );
    while rx.try_recv().is_ok() {}

    enter_world(&mut world, |_| {
        let untouched = FfiAudioCpuCost {
            avg_micros: 99,
            max_micros: 99,
            window: 99,
            measurements: 99,
        };
        let (status, cost) = kept(untouched, |out| acacia_audio_effect_get_cost(effect, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((cost.window, cost.measurements), (0, 0));
        assert_eq!(acacia_audio_effect_reset_cost(effect), StatusCode::Ok);
        assert_eq!(acacia_audio_reset_costs(), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_reset_costs(), StatusCode::Ok);
        let (status, cost) = kept(untouched, |out| acacia_audio_effect_get_cost(effect, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((cost.window, cost.measurements), (2, 0));
        assert_eq!(acacia_audio_mixer_reset_bus_cost(0), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_reset_bus_cost(u32::MAX), StatusCode::InvalidArgument);
        let marked = FfiAudioBusCpuCost {
            exclusive_avg_micros: 99,
            exclusive_max_micros: 99,
            inclusive_avg_micros: 99,
            inclusive_max_micros: 99,
            exclusive_window: 99,
            exclusive_measurements: 99,
            inclusive_window: 99,
            inclusive_measurements: 99,
        };
        let (status, bus_cost) = kept(marked, |out| acacia_audio_mixer_get_bus_cost(0, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((bus_cost.exclusive_window, bus_cost.inclusive_window), (2, 2));
        assert_eq!(
            (bus_cost.exclusive_measurements, bus_cost.inclusive_measurements),
            (0, 0)
        );
        assert_eq!(acacia_audio_effect_remove(effect), StatusCode::Ok);
        assert_eq!(acacia_audio_effect_reset_cost(effect), StatusCode::InvalidArgument);
        let (status, queried) = kept(blank, |out| {
            acacia_audio_voice_add_effect(voice.raw(), AudioEffectKind::Gain as u8, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(queried.generation, effect.generation);
        assert_eq!(
            acacia_audio_effect_set_param(effect, param(AudioEffectKind::Gain, 0), 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_effect_remove(effect), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_effect_get_param(queried, param(AudioEffectKind::Gain, 0)),
            0.0
        );
    })
    .expect("no world is bound");
}

#[test]
fn effect_controls_preserve_mirror_under_backpressure_and_reuse_vacant_slots() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(audio.into_audio());
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_bus_add_effect(0, AudioEffectKind::Gain as u8, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(acacia_audio_bus_get_effect_count(0), 0);
        let (status, slot) = kept(UNSET, |out| {
            acacia_audio_bus_add_effect(0, AudioEffectKind::Gain as u8, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(slot.slot, 0);
        assert_eq!(acacia_audio_bus_get_effect_count(0), 1);
        assert_eq!(
            acacia_audio_effect_get_kind(slot),
            i32::from(AudioEffectKind::Gain as u8)
        );
        assert_eq!(
            acacia_audio_effect_set_param(slot, param(AudioEffectKind::Gain, 0), -6.0),
            StatusCode::PoolFull
        );
        assert_eq!(
            acacia_audio_effect_get_param(slot, param(AudioEffectKind::Gain, 0)),
            0.0
        );
        assert_eq!(acacia_audio_effect_remove(slot), StatusCode::PoolFull);
        assert_eq!(acacia_audio_effect_set_bypass(slot, 1), StatusCode::PoolFull);
        assert_eq!(acacia_audio_effect_get_bypass(slot), 0);
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_effect_set_param(slot, param(AudioEffectKind::Gain, 0), -6.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_effect_get_param(slot, param(AudioEffectKind::Gain, 0)),
            -6.0
        );
        let AudioCommand::SetBusEffectParam { value, .. } = rx.recv().unwrap() else {
            panic!("parameter command")
        };
        assert_eq!(value.borrowed(), (-6.0).into());
        assert_eq!(
            acacia_audio_effect_set_param(slot, param(AudioEffectKind::Gain, 0), f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_effect_set_param(slot, param(AudioEffectKind::Gain, 99), 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_effect_set_bypass(slot, 2), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_effect_set_bypass(slot, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_effect_get_bypass(slot), 1);
        rx.recv().unwrap();
        assert_eq!(acacia_audio_effect_remove(slot), StatusCode::Ok);
        let removed = slot;
        assert_eq!(acacia_audio_bus_get_effect_count(0), 0);
        assert!(acacia_audio_effect_get_param(slot, param(AudioEffectKind::Gain, 0)).is_nan());
        assert_eq!(acacia_audio_effect_get_kind(slot), -1);
        assert_eq!(acacia_audio_effect_remove(slot), StatusCode::InvalidArgument);
        rx.recv().unwrap();
        let (status, slot) = kept(UNSET, |out| {
            acacia_audio_bus_add_effect(0, AudioEffectKind::Pan as u8, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(slot.slot, 0);
        assert_ne!(removed.generation, slot.generation);
        assert!(acacia_audio_effect_get_param(removed, param(AudioEffectKind::Gain, 0)).is_nan());
        assert_eq!(acacia_audio_effect_remove(removed), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_effect_set_param(removed, param(AudioEffectKind::Gain, 0), 0.5),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_effect_set_bypass(removed, 1), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_effect_get_kind(slot),
            i32::from(AudioEffectKind::Pan as u8)
        );
        assert_eq!(
            kept(removed, |out| acacia_audio_bus_get_effect(0, 0, out)),
            (StatusCode::Ok, slot)
        );
        let wrong_target = FfiAudioEffectHandle { target_kind: 1, ..slot };
        assert_eq!(acacia_audio_effect_remove(wrong_target), StatusCode::InvalidArgument);
        let malformed = FfiAudioEffectHandle {
            target_kind: 255,
            ..slot
        };
        assert_eq!(acacia_audio_effect_remove(malformed), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn effect_creation_rejects_unknown_types_and_full_chains_without_overwriting_output() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    let slot = enter_world(&mut world, |_| {
        assert_eq!(
            kept(UNSET, |out| acacia_audio_bus_add_effect(0, 255, out)),
            (StatusCode::InvalidArgument, UNSET)
        );
        assert_eq!(
            kept(UNSET, |out| acacia_audio_bus_add_effect(
                u32::MAX,
                AudioEffectKind::Gain as u8,
                out
            )),
            (StatusCode::InvalidArgument, UNSET)
        );
        let mut slot = UNSET;
        for expected in 0..8 {
            let (status, added) = kept(slot, |out| {
                acacia_audio_bus_add_effect(0, AudioEffectKind::Gain as u8, out)
            });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(added.slot, expected);
            slot = added;
        }
        assert_eq!(
            kept(slot, |out| acacia_audio_bus_add_effect(
                0,
                AudioEffectKind::Gain as u8,
                out
            )),
            (StatusCode::InvalidArgument, slot)
        );
        assert_eq!(slot.slot, 7);
        slot
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_bus_get_effect_count(0), -1);
    assert_eq!(acacia_audio_effect_get_bypass(slot), FFI_ERROR_BOOL);
    assert_eq!(acacia_audio_effect_get_load_state(slot), -1);
}

#[test]
fn effect_cost_reads_an_occupied_slot_and_refuses_the_rest_without_writing() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    let untouched = FfiAudioCpuCost {
        avg_micros: 7,
        max_micros: 7,
        window: 7,
        measurements: 7,
    };
    let slot = enter_world(&mut world, |_| {
        let (status, slot) = kept(UNSET, |out| {
            acacia_audio_bus_add_effect(0, AudioEffectKind::Gain as u8, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            kept(untouched, |out| acacia_audio_effect_get_cost(
                FfiAudioEffectHandle {
                    slot: slot.slot + 1,
                    ..slot
                },
                out
            )),
            (StatusCode::InvalidArgument, untouched)
        );
        assert_eq!(
            kept(untouched, |out| acacia_audio_effect_get_cost(
                FfiAudioEffectHandle {
                    target_id: u32::MAX,
                    ..slot
                },
                out
            )),
            (StatusCode::InvalidArgument, untouched)
        );
        assert_eq!(
            acacia_audio_effect_get_cost(slot, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            kept(untouched, |out| acacia_audio_effect_get_cost(slot, out)),
            (
                StatusCode::Ok,
                FfiAudioCpuCost {
                    avg_micros: 0,
                    max_micros: 0,
                    window: 0,
                    measurements: 0,
                }
            ),
            "nothing has rendered"
        );
        slot
    })
    .expect("no world is bound");
    assert_eq!(
        kept(untouched, |out| acacia_audio_effect_get_cost(slot, out)),
        (StatusCode::InternalError, untouched)
    );
    assert_eq!(acacia_audio_effect_reset_cost(slot), StatusCode::InternalError);
    assert_eq!(acacia_audio_mixer_reset_bus_cost(0), StatusCode::InternalError);
    assert_eq!(acacia_audio_reset_costs(), StatusCode::InternalError);
    assert_eq!(acacia_audio_mixer_reset_costs(), StatusCode::InternalError);
}

#[test]
fn bus_latency_reports_intrinsic_frames_and_preserves_output_on_error() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let handle = mixer
        .add_effect(
            AudioBusId::MASTER,
            &acacia_audio::AudioEffectConfig::Limiter {
                ceiling_db: 0.0,
                lookahead_ms: 5.0,
                release_ms: 0.0,
            },
        )
        .unwrap();
    let mut world = World::new();
    world.insert_resource(mixer);
    enter_world(&mut world, |_| {
        assert_eq!(
            kept(99, |out| acacia_audio_effect_get_latency_frames(handle.into_ffi(), out)),
            (StatusCode::Ok, 240)
        );
        assert_eq!(
            kept(99, |out| acacia_audio_bus_get_effect_latency_frames(0, out)),
            (StatusCode::Ok, 240)
        );
        assert_eq!(
            kept(240, |out| acacia_audio_bus_get_effect_latency_frames(999, out)),
            (StatusCode::InvalidArgument, 240)
        );
        assert_eq!(
            acacia_audio_effect_get_latency_frames(handle.into_ffi(), Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

/// A game's own effect: one `gain` parameter that multiplies the signal.
struct Scale(f32);

impl Scale {
    const PARAMS: &'static [AudioEffectParameterInfo] = &[AudioEffectParameterInfo::new("gain", 0.0, 4.0, 1.0)];
}

impl AudioEffectProcessor for Scale {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _rate: u32,
        _sidechain: Option<acacia_audio::AudioEffectSidechain<'_>>,
    ) {
        for sample in &mut buffer[..frames * channels] {
            *sample *= self.0;
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: acacia_audio_effects::effects::AudioEffectParameterValue<'_>) -> bool {
        match Self::PARAMS.get(index) {
            Some(param) => {
                let Some(value) = acacia_audio_effects::engine::float_value(&value) else {
                    return false;
                };
                self.0 = value.clamp(
                    acacia_audio_effects::engine::float_bounds(param).unwrap().0,
                    acacia_audio_effects::engine::float_bounds(param).unwrap().1,
                );
                true
            }
            None => false,
        }
    }
    fn param(&self, index: usize) -> Option<acacia_audio_effects::effects::AudioEffectParameterValue<'_>> {
        ((index == 0).then_some(self.0)).map(Into::into)
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        "Scale"
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
}

#[test]
fn managed_code_tunes_a_custom_effect_but_cannot_add_one() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    enter_world(&mut world, |scope| {
        assert_eq!(
            kept(UNSET, |out| acacia_audio_bus_add_effect(
                0,
                AudioEffectKind::Custom as u8,
                out
            )),
            (StatusCode::InvalidArgument, UNSET)
        );
        assert!(peek_last_error().contains("custom effects are inserted from Rust"));
        assert!(rx.try_recv().is_err());

        // A Rust script inserts the effect; managed code sees an ordinary slot.
        let slot: FfiAudioEffectHandle = scope
            .with_mut(|world| {
                world
                    .resource_mut::<AudioMixer>()
                    .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(Scale(1.0)))
                    .unwrap()
            })
            .into_ffi();
        assert_eq!(acacia_audio_bus_get_effect_count(0), 1);
        assert_eq!(
            acacia_audio_effect_get_kind(slot),
            i32::from(AudioEffectKind::Custom as u8)
        );
        assert_eq!(
            acacia_audio_effect_get_param(slot, param(AudioEffectKind::Custom, 0)),
            1.0
        );
        assert_eq!(
            acacia_audio_effect_set_param(slot, param(AudioEffectKind::Custom, 0), 10.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_effect_get_param(slot, param(AudioEffectKind::Custom, 0)),
            4.0
        );
        assert_eq!(
            acacia_audio_effect_set_param(slot, param(AudioEffectKind::Custom, 1), 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_effect_remove(slot), StatusCode::Ok);
        assert_eq!(acacia_audio_bus_get_effect_count(0), 0);
    })
    .expect("no world is bound");
}

#[cfg(feature = "convolution")]
#[test]
fn convolution_exposes_waiting_loading_and_failed_states() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let waiting = mixer
        .add_effect(
            acacia_audio::AudioBusId::MASTER,
            &acacia_audio::AudioEffectConfig::for_kind(AudioEffectKind::ConvolutionReverb).unwrap(),
        )
        .unwrap();
    let loading = mixer
        .add_effect(
            acacia_audio::AudioBusId::MASTER,
            &acacia_audio::AudioEffectConfig::ConvolutionReverb {
                ir: "room".into(),
                mix: 1.0,
                gain_db: 0.0,
            },
        )
        .unwrap();
    let mut world = World::new();
    world.insert_resource(mixer);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_effect_get_load_state(waiting.into_ffi()), 1);
        assert_eq!(acacia_audio_effect_get_load_state(loading.into_ffi()), 2);
    })
    .expect("no world is bound");
    world.resource_mut::<AudioMixer>().update_impulse_responses(|path| {
        assert_eq!(path, "room");
        Err(acacia_audio::AudioError::Decode("missing room asset".into()))
    });
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_effect_get_load_state(loading.into_ffi()), 3);
        let mut bytes = [0u8; 128];
        // SAFETY: `bytes` is writable for the capacity passed with it.
        let len = unsafe { acacia_audio_effect_get_error(loading.into_ffi(), bytes.as_mut_ptr(), 128) };
        assert!(len > 0);
        assert!(
            std::str::from_utf8(&bytes[..len as usize])
                .unwrap()
                .contains("missing room asset")
        );
    })
    .expect("no world is bound");
}
