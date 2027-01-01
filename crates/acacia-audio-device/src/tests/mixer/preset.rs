use crate::*;
#[cfg(feature = "convolution")]
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::CurveShape;
#[cfg(feature = "convolution")]
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
#[cfg(feature = "convolution")]
use acacia_audio_mixer_control::control::AudioEffectLoadState;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_clock::{AudioAutomationPoint, AudioAutomationTarget};
use acacia_audio_core::{AudioBusId, AudioError, RenderLimits, channels::AudioSpeakerLayout, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator, voice::preset::AudioPreset,
    voice::routing::VoiceSend,
};

use acacia_benchmark_support::counting_alloc::measure_memory_operations;

struct Harness {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    queue: crossbeam_channel::Receiver<AudioCommand>,
    dry: AudioBusId,
    wet: AudioBusId,
}

impl Harness {
    fn new(capacity: usize) -> Self {
        let config = AudioMixerSettings {
            buffer_size: 64,
            sample_rate: 48_000,
            mix_layout: Some(AudioSpeakerLayout::mono()),
            buses: ["dry", "wet", "other"]
                .into_iter()
                .map(|name| acacia_audio_mixer::config::AudioBusConfig {
                    name: name.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let (tx, queue) = crossbeam_channel::bounded(capacity);
        let mut audio = AudioState::new(tx, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let dry = mixer.find_bus("dry").unwrap();
        let wet = mixer.find_bus("wet").unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.prepare_render(RenderLimits::new(64, 1), 48_000).unwrap();
        let clip = AudioClip::buffered(std::sync::Arc::from([1.0; 64]), 48_000, 1, 64, 64.0 / 48_000.0);
        audio
            .play(
                &clip,
                &AudioPlayOptions {
                    bus: dry,
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut result = Self {
            audio,
            mixer,
            engine,
            queue,
            dry,
            wet,
        };
        result.drain();
        result
    }

    fn drain(&mut self) {
        while let Ok(command) = self.queue.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    fn render(&mut self) -> [f32; 64] {
        let mut output = [0.0; 64];
        self.engine.render(&mut output, 64, 1, 48_000);
        output
    }

    fn gain(&self) -> AudioPreset {
        AudioPreset {
            effects: vec![AudioEffectConfig::Gain { gain_db: -6.0206 }.into()],
            sends: vec![VoiceSend {
                bus: self.wet,
                level: 0.25,
                tap: AudioSendTap::PostFader,
            }],
            ..Default::default()
        }
    }
}

fn close(signal: &[f32], expected: f32) {
    assert!(
        signal.iter().all(|sample| (*sample - expected).abs() < 1e-5),
        "{signal:?} != {expected}"
    );
}

#[test]
fn bus_preset_installs_effects_modulators_and_sends_in_one_allocation_free_command() {
    let mut h = Harness::new(8);
    let mut preset = h.gain();
    preset.modulators = vec![Some(AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 100.0,
        phase: 0.0,
        min: 0.5,
        max: 0.5,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    })];
    h.mixer.apply_preset(h.dry, &preset).unwrap();
    assert_eq!(h.queue.len(), 1);
    let handle = h.mixer.effect_handle(h.dry, 0).unwrap();
    assert!(h.mixer.modulator_handle(h.dry, 0).unwrap().is_some());
    let command = h.queue.recv().unwrap();
    let mut output = [0.0; 64];
    let operations = measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut output, 64, 1, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    close(&output, 0.3125);
    h.mixer.apply_preset(h.dry, &AudioPreset::default()).unwrap();
    assert!(h.mixer.effect(handle).is_none());
    assert!(h.mixer.modulator_handle(h.dry, 0).unwrap().is_none());
    h.drain();
    close(&h.render(), 1.0);
}

#[test]
fn bus_preset_rejections_preserve_handles_routing_and_rendered_audio() {
    let mut h = Harness::new(1);
    h.mixer.apply_preset(h.dry, &h.gain()).unwrap();
    let handle = h.mixer.effect_handle(h.dry, 0).unwrap();
    assert!(matches!(
        h.mixer.apply_preset(h.dry, &AudioPreset::default()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.mixer.effect_handle(h.dry, 0), Some(handle));
    h.drain();
    let mut invalid = h.gain();
    invalid.sends[0].bus = h.dry;
    assert!(h.mixer.apply_preset(h.dry, &invalid).is_err());
    assert!(h.queue.is_empty());
    let memory = h.audio.memory();
    let used = memory.usage(None).reserved_bytes;
    memory.set_limit(None, used).unwrap();
    assert!(matches!(
        h.mixer.apply_preset(h.dry, &h.gain()),
        Err(AudioError::MemoryBudget { .. })
    ));
    memory.set_limit(None, u64::MAX).unwrap();
    assert_eq!(h.mixer.effect_handle(h.dry, 0), Some(handle));
    close(&h.render(), 0.625);
}

#[test]
fn bus_preset_cannot_replace_audio_with_a_routing_cycle() {
    let mut h = Harness::new(8);
    h.mixer.set_send(h.wet, h.dry, 0.5, AudioSendTap::PostFader).unwrap();
    h.drain();
    assert!(h.mixer.apply_preset(h.dry, &h.gain()).is_err());
    assert!(h.queue.is_empty());
    assert_eq!(h.mixer.effect_handle(h.dry, 0), None);
    close(&h.render(), 1.0);
}

#[test]
fn bus_presets_preserve_matching_send_automation_and_retire_replaced_targets() {
    let mut h = Harness::new(8);
    h.mixer.set_send(h.dry, h.wet, 0.25, AudioSendTap::PostFader).unwrap();
    let handle = h
        .mixer
        .schedule_automation(
            AudioAutomationTarget::BusSend {
                source: h.dry,
                destination: h.wet,
                tap: AudioSendTap::PostFader,
            },
            &[AudioAutomationPoint {
                dsp_sample: 0,
                value: 0.5,
                shape: CurveShape::Linear,
            }],
        )
        .unwrap();
    h.drain();
    h.mixer.apply_preset(h.dry, &h.gain()).unwrap();
    assert_eq!(h.mixer.automation_points(handle).unwrap()[0].value, 0.5);
    h.drain();
    close(&h.render(), 0.5 * (1.0 + 0.25 * 0.5));
    let mut changed = h.gain();
    changed.sends[0].tap = AudioSendTap::PreFader;
    h.mixer.apply_preset(h.dry, &changed).unwrap();
    assert!(h.mixer.automation_points(handle).is_err());
    let command = h.queue.recv().unwrap();
    let operations = measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    close(&h.render(), 0.625);
}

#[cfg(feature = "convolution")]
fn room() -> AudioPreset {
    AudioPreset {
        effects: ["first", "second"]
            .into_iter()
            .map(|ir| {
                AudioEffectConfig::ConvolutionReverb {
                    ir: ir.into(),
                    mix: 1.0,
                    gain_db: 0.0,
                }
                .into()
            })
            .collect(),
        ..Default::default()
    }
}

#[cfg(feature = "convolution")]
fn impulse(gain: f32) -> acacia_loader::Handle<AudioClip> {
    let handle = acacia_loader::Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(std::sync::Arc::from([gain]), 48_000, 1, 1, 1.0 / 48_000.0),
    );
    handle
}

#[cfg(feature = "convolution")]
#[test]
fn bus_preset_waits_for_every_asset_and_retries_full_queue_without_partial_installation() {
    let mut h = Harness::new(1);
    h.mixer.apply_preset(h.dry, &h.gain()).unwrap();
    h.drain();
    let old = h.mixer.effect_handle(h.dry, 0).unwrap();
    h.mixer.apply_preset(h.dry, &room()).unwrap();
    let second = acacia_loader::Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&second);
    h.mixer
        .update_impulse_responses(|path| Ok(if path == "first" { impulse(0.5) } else { second.clone() }));
    assert_eq!(h.mixer.preset_load_state(h.dry), Some(&AudioEffectLoadState::Loading));
    assert_eq!(h.mixer.effect_handle(h.dry, 0), Some(old));
    assert!(h.queue.is_empty());
    close(&h.render(), 0.625);
    acacia_loader::engine::handle_set_loaded(
        &second,
        AudioClip::buffered(std::sync::Arc::from([0.25]), 48_000, 1, 1, 1.0 / 48_000.0),
    );
    h.mixer.set_bus_muted(h.wet, false).unwrap();
    h.mixer.update_impulse_responses(|_| panic!("assets retained"));
    assert_eq!(h.mixer.effect_handle(h.dry, 0), Some(old));
    h.drain();
    h.mixer.update_impulse_responses(|_| panic!("prepared assets retained"));
    assert_eq!(h.queue.len(), 1);
    assert_eq!(h.mixer.preset_load_state(h.dry), Some(&AudioEffectLoadState::Ready));
    assert!(h.mixer.effect(old).is_none());
    let command = h.queue.recv().unwrap();
    let operations = measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for _ in 0..8 {
        h.render();
    }
    close(&h.render(), 0.125);
}

#[cfg(feature = "convolution")]
#[test]
fn bus_preset_loading_failure_and_stale_target_preserve_the_active_chain() {
    let mut h = Harness::new(8);
    h.mixer.apply_preset(h.dry, &h.gain()).unwrap();
    h.drain();
    let old = h.mixer.effect_handle(h.dry, 0).unwrap();
    h.mixer.apply_preset(h.dry, &room()).unwrap();
    h.mixer.update_impulse_responses(|path| {
        if path == "first" {
            Ok(impulse(0.5))
        } else {
            Err(AudioError::Decode("missing second room".into()))
        }
    });
    assert!(matches!(
        h.mixer.preset_load_state(h.dry),
        Some(AudioEffectLoadState::Failed(_))
    ));
    assert_eq!(h.mixer.effect_handle(h.dry, 0), Some(old));
    assert!(h.queue.is_empty());
    close(&h.render(), 0.625);
    h.mixer.apply_preset(h.dry, &room()).unwrap();
    h.mixer.remove_effect(old).unwrap();
    h.drain();
    h.mixer
        .update_impulse_responses(|_| panic!("stale target must reject before loading"));
    assert!(matches!(
        h.mixer.preset_load_state(h.dry),
        Some(AudioEffectLoadState::Failed(_))
    ));
    assert_eq!(h.mixer.effect_handle(h.dry, 0), None);
    assert!(h.queue.is_empty());
    close(&h.render(), 1.25);
}

#[cfg(feature = "convolution")]
#[test]
fn bus_preset_uses_snapshot_values_at_installation_and_restores_its_own_base() {
    let mut h = Harness::new(8);
    h.mixer.apply_preset(h.dry, &h.gain()).unwrap();
    h.drain();
    let mut preset = room();
    preset.effects[0] = AudioEffectConfig::Gain { gain_db: 0.0 }.into();
    h.mixer.apply_preset(h.dry, &preset).unwrap();
    h.mixer
        .register_snapshot(&AudioSnapshot {
            name: "quiet".into(),
            priority: 1,
            bus_volumes: Vec::new(),
            effect_params: vec![("dry".into(), 0, 0, -12.0)],
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        })
        .unwrap();
    h.mixer.activate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    h.mixer.update_impulse_responses(|_| Ok(impulse(0.25)));
    h.drain();
    for _ in 0..8 {
        h.render();
    }
    close(&h.render(), 0.25 * 10.0_f32.powf(-12.0 / 20.0));
    h.mixer.deactivate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    close(&h.render(), 0.25);
}
