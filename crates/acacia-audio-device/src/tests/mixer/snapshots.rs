use crate::{AudioMixer, AudioState};
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::{AudioAutomationPoint, AudioAutomationTarget};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioBusId, AudioError, clip::AudioClip};
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::{effects::AudioEffectConfig, effects::AudioEffectKind};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioMixerSettings, event::snapshot::AudioSnapshot, state::options::AudioPlayOptions,
};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::sync::Arc;

#[path = "snapshots/priority.rs"]
mod priority;

struct Harness {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}
impl Harness {
    fn new(capacity: usize) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            sample_rate: 1_000,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(capacity);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            engine,
            receiver,
        }
    }
    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }
    fn play(&mut self) {
        let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1_000, 1, 4, 0.004);
        self.audio
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        self.drain();
    }
    fn activate(&mut self, data: AudioSnapshot) {
        self.mixer.register_snapshot(&data).unwrap();
        self.mixer
            .activate_snapshot(&data.name, AudioFade::linear(data.fade_in_seconds))
            .unwrap();
    }
    fn render(&mut self, frames: usize) -> Vec<f32> {
        self.drain();
        let mut output = vec![0.0; frames];
        self.engine.render(&mut output, frames, 1, 1_000);
        self.engine.advance_clock(frames as u64);
        output
    }
}

fn snapshot(name: &str, db: f32, fade: f32) -> AudioSnapshot {
    AudioSnapshot {
        name: name.into(),
        priority: 1,
        bus_volumes: vec![("Master".into(), db)],
        effect_params: Vec::new(),
        fade_in_seconds: fade,
        fade_out_seconds: fade,
    }
}

#[test]
fn snapshot_fade_continues_on_the_audio_clock_and_preserves_base_volume() {
    let mut h = Harness::new(32);
    h.play();
    h.mixer
        .set_bus_volume(AudioBusId::MASTER, 0.5, AudioFade::IMMEDIATE)
        .unwrap();
    h.activate(snapshot("underwater", -12.0, 1.0));
    h.mixer.update_snapshots().unwrap();
    let output = h.render(1_001);
    assert!((output[0] - 0.5).abs() < 1e-6);
    assert!((output[500] - 0.5 * 10.0_f32.powf(-6.0 / 20.0)).abs() < 1e-6);
    assert!((output[1_000] - 0.5 * 10.0_f32.powf(-12.0 / 20.0)).abs() < 1e-6);
    assert_eq!(h.mixer.bus(AudioBusId::MASTER).unwrap().volume, 0.5);
    h.mixer
        .deactivate_snapshot("underwater", AudioFade::linear(1.0))
        .unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(1_001);
    assert!((output[1_000] - 0.5).abs() < 1e-6);
}

#[test]
fn a_snapshot_blends_over_its_authored_fades_unless_one_is_passed() {
    let level = |db: f32| 10.0_f32.powf(db / 20.0);
    let mut h = Harness::new(32);
    h.play();
    let mut room = snapshot("room", -12.0, 1.0);
    room.fade_out_seconds = 0.5;
    h.mixer.register_snapshot(&room).unwrap();

    h.mixer.activate_snapshot("room", None).unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(1_001);
    assert!((output[500] - level(-6.0)).abs() < 1e-6);
    assert!((output[1_000] - level(-12.0)).abs() < 1e-6);

    h.mixer.deactivate_snapshot("room", None).unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(501);
    assert!((output[250] - level(-6.0)).abs() < 1e-6);
    assert!((output[500] - 1.0).abs() < 1e-6);

    h.mixer.activate_snapshot("room", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert!((h.render(1)[0] - level(-12.0)).abs() < 1e-6);
}

#[test]
fn highest_priority_snapshot_wins_and_removing_it_restores_the_lower_one() {
    let mut h = Harness::new(32);
    h.play();
    h.activate(snapshot("low", -6.0, 0.0));
    let mut high = snapshot("high", -12.0, 0.0);
    high.priority = 2;
    h.activate(high);
    h.mixer.update_snapshots().unwrap();
    assert!((h.render(1)[0] - 10.0_f32.powf(-12.0 / 20.0)).abs() < 1e-6);
    h.mixer.deactivate_snapshot("high", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert!((h.render(1)[0] - 10.0_f32.powf(-6.0 / 20.0)).abs() < 1e-6);
}

#[test]
fn snapshot_effect_overrides_restore_the_latest_base_parameter() {
    let mut h = Harness::new(32);
    h.mixer
        .set_effect(AudioBusId::MASTER, 0, Some(&AudioEffectConfig::Gain { gain_db: 0.0 }))
        .unwrap();
    h.drain();
    let mut snapshot = snapshot("filtered", 0.0, 0.0);
    snapshot.effect_params.push(("Master".into(), 0, 0, -12.0));
    h.activate(snapshot);
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -12.0);
    h.mixer
        .set_effect_param(h.mixer.effect_handle(AudioBusId::MASTER, 0).unwrap(), 0, -3.0)
        .unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -12.0);
    assert_eq!(
        h.mixer.bus(AudioBusId::MASTER).unwrap().effects[0]
            .as_ref()
            .unwrap()
            .values[0]
            .float()
            .unwrap(),
        -3.0
    );
    h.mixer.deactivate_snapshot("filtered", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -3.0);
}

#[test]
fn an_effect_replaced_under_a_snapshot_gets_its_base_back_when_the_snapshot_ends() {
    let mut h = Harness::new(32);
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    let slot = h.mixer.add_effect(AudioBusId::MASTER, &gain).unwrap();
    let mut snapshot = snapshot("filtered", 0.0, 0.0);
    snapshot.effect_params.push(("Master".into(), 0, 0, -12.0));
    h.activate(snapshot);
    h.mixer.update_snapshots().unwrap();
    h.mixer.remove_effect(slot).unwrap();
    let replacement = h.mixer.add_effect(AudioBusId::MASTER, &gain).unwrap();
    assert_eq!(replacement.slot(), slot.slot());
    assert_ne!(replacement.generation(), slot.generation());
    assert!(h.mixer.effect(slot).is_none());
    h.drain();
    assert_eq!(effect_value(&h), -12.0, "the replacement starts under the snapshot");

    // No update ran since the replacement, and the base still comes back.
    h.mixer.deactivate_snapshot("filtered", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), 0.0);
}

fn effect_value(h: &Harness) -> f32 {
    h.engine.graph.buses[0].effects.slots[0]
        .as_ref()
        .unwrap()
        .effect()
        .param(0)
        .and_then(|value| acacia_audio_effects::engine::float_value(&value))
        .unwrap()
}

#[test]
fn snapshots_drive_and_restore_the_last_multiband_parameter() {
    use acacia_audio_effects::effects::MultibandDynamics;
    let mut h = Harness::new(32);
    let config = AudioEffectConfig::for_kind(AudioEffectKind::MultibandDynamics).unwrap();
    let handle = h.mixer.add_effect(AudioBusId::MASTER, &config).unwrap();
    let mut data = snapshot("bright", 0.0, 0.0);
    let index = MultibandDynamics::HIGH_GAIN_DB as u8;
    data.effect_params
        .push(("Master".into(), handle.slot() as u8, index, 6.0));
    h.activate(data);
    h.mixer.update_snapshots().unwrap();
    h.drain();
    let value = |h: &Harness| {
        h.engine.graph.buses[0].effects.slots[handle.slot()]
            .as_ref()
            .unwrap()
            .effect()
            .param(usize::from(index))
            .and_then(|value| acacia_audio_effects::engine::float_value(&value))
            .unwrap()
    };
    assert_eq!(value(&h), 6.0);
    h.mixer.set_effect_param(handle, usize::from(index), -3.0).unwrap();
    h.drain();
    assert_eq!(value(&h), 6.0);
    h.mixer.deactivate_snapshot("bright", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(value(&h), -3.0);
}

#[test]
fn snapshot_retries_full_queue_and_callback_has_no_memory_operations() {
    let mut h = Harness::new(1);
    h.play();
    h.mixer
        .set_bus_volume(AudioBusId::MASTER, 0.5, AudioFade::IMMEDIATE)
        .unwrap();
    h.activate(snapshot("quiet", -6.0, 0.5));

    assert!(matches!(h.mixer.update_snapshots(), Err(AudioError::CommandQueueFull)));
    h.drain();
    h.mixer.update_snapshots().unwrap();
    let command = h.receiver.recv().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut [0.0; 512], 512, 1, 1_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(
        h.engine.graph.buses[0].snapshot.gain_at(500),
        10.0_f32.powf(-6.0 / 20.0)
    );
}

#[test]
fn named_snapshot_fade_overrides_drive_the_callback_curve_and_active_query() {
    let mut h = Harness::new(32);
    h.play();
    h.mixer.register_snapshot(&snapshot("room", -12.0, 3.0)).unwrap();
    assert_eq!(h.mixer.snapshot("room").unwrap().fade_in_seconds, 3.0);
    assert!(!h.mixer.snapshot_active("room"));
    assert!(h.mixer.activate_snapshot("missing", AudioFade::IMMEDIATE).is_err());
    h.mixer.activate_snapshot("room", AudioFade::ease_in(1.0)).unwrap();
    assert!(h.mixer.snapshot_active("room"));
    h.mixer.update_snapshots().unwrap();
    let output = h.render(501);
    assert_eq!(output[0], 1.0);
    assert!((output[250] - 10.0_f32.powf(-0.75 / 20.0)).abs() < 1e-6);
    assert!((output[500] - 10.0_f32.powf(-3.0 / 20.0)).abs() < 1e-6);
    assert!(
        h.mixer
            .deactivate_snapshot("room", AudioFade::linear(f32::NAN))
            .is_err()
    );
    assert!(h.mixer.snapshot_active("room"));
    h.mixer.deactivate_snapshot("room", AudioFade::ease_out(1.0)).unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(1_001);
    let from_db = -12.0 * 0.501_f32.powi(2);
    assert!((output[0] - 10.0_f32.powf(from_db / 20.0)).abs() < 1e-6);
    assert!((output[500] - 10.0_f32.powf(from_db * 0.25 / 20.0)).abs() < 1e-6);
    assert_eq!(output[1_000], 1.0);
    assert!(!h.mixer.snapshot_active("room"));
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.mixer.bus_volume(AudioBusId::MASTER), Some(1.0));
    assert_eq!(h.mixer.snapshot("room").unwrap().fade_out_seconds, 3.0);
}

#[test]
fn reactivation_uses_the_current_weight_and_registration_revalidates_effect_slots() {
    let mut h = Harness::new(32);
    let slot = h
        .mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    h.drain();
    let mut data = snapshot("filter", 0.0, 2.0);
    data.bus_volumes.clear();
    data.effect_params.push(("Master".into(), slot.slot() as u8, 0, -12.0));
    h.mixer.register_snapshot(&data).unwrap();
    h.mixer.activate_snapshot("filter", AudioFade::ease_in(1.0)).unwrap();
    h.render(500);
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -3.0);
    h.mixer.deactivate_snapshot("filter", AudioFade::linear(1.0)).unwrap();
    h.render(500);
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -1.5);
    h.mixer.activate_snapshot("filter", AudioFade::linear(1.0)).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -1.5);
    h.mixer.remove_effect(slot).unwrap();
    h.drain();
    assert!(h.mixer.activate_snapshot("filter", AudioFade::IMMEDIATE).is_err());
    assert!(h.mixer.register_snapshot(&data).is_err());
}

#[test]
fn cancelling_clock_automation_preserves_snapshot_and_latest_base_gain() {
    let mut h = Harness::new(32);
    let clip = AudioClip::buffered(Arc::from([1.0; 1024]), 1_000, 1, 1024, 1.024);
    let voice = h.audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let point = AudioAutomationPoint {
        dsp_sample: 0,
        value: 0.5,
        shape: CurveShape::Linear,
    };
    let gain = h
        .audio
        .schedule_automation(AudioAutomationTarget::VoiceGain(voice), &[point])
        .unwrap();
    let bus = h
        .mixer
        .schedule_automation(AudioAutomationTarget::BusGain(AudioBusId::MASTER), &[point])
        .unwrap();
    h.activate(snapshot("quiet", -6.0, 0.0));
    h.mixer.update_snapshots().unwrap();
    h.audio.set_volume(voice, 0.8, AudioFade::IMMEDIATE).unwrap();
    h.mixer
        .set_bus_volume(AudioBusId::MASTER, 0.4, AudioFade::IMMEDIATE)
        .unwrap();
    let expected = 0.8 * 0.4 * 10.0_f32.powf(-6.0 / 20.0);
    assert!((h.render(1)[0] - expected * 0.25).abs() < 1e-6);
    h.audio.cancel_automation(gain).unwrap();
    assert!((h.render(1)[0] - expected * 0.5).abs() < 1e-6);
    h.mixer.cancel_automation(bus).unwrap();
    assert!((h.render(1)[0] - expected).abs() < 1e-6);
    assert!(h.audio.automation_points(gain).is_err());
    assert!(h.mixer.automation_points(bus).is_err());
    h.mixer.deactivate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert!((h.render(1)[0] - 0.32).abs() < 1e-6);
}
