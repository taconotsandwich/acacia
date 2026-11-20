//! Effects a game brings: inserted from Rust through `add_custom_effect`,
//! then tuned, bypassed, overridden by snapshots and removed exactly like a
//! built-in effect.

use crate::mixer::control::AudioMixerInternal as _;
use std::sync::Arc;
use std::time::Duration;

use crate::test_allocation::{MemoryOperations, measure_memory_operations};
use crate::*;

mod native_processors;
mod parameter_memory;
mod typed_parameters;

/// Multiplies the signal by its one parameter.
struct Scale {
    gain: f32,
    kind: DspEffectKind,
}

impl Scale {
    const PARAMS: &'static [DspParam] = &[DspParam::new("gain", 0.0, 4.0, 1.0)];

    fn boxed() -> Box<dyn DspEffect> {
        Box::new(Self {
            gain: 1.0,
            kind: DspEffectKind::Custom,
        })
    }
}

impl DspEffect for Scale {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _rate: u32,
        _sidechain: Option<acacia_audio_dsp::dsp::DspSidechain<'_>>,
    ) {
        for sample in &mut buffer[..frames * channels] {
            *sample *= self.gain;
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: acacia_audio_dsp::dsp::DspValue<'_>) -> bool {
        match acacia_audio_dsp::dsp::clamp_param(Self::PARAMS, index, value) {
            Some(value) => {
                self.gain = value;
                true
            }
            None => false,
        }
    }
    fn param(&self, index: usize) -> Option<acacia_audio_dsp::dsp::DspValue<'_>> {
        ((index == 0).then_some(self.gain)).map(Into::into)
    }
    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        "Scale"
    }
    fn kind(&self) -> DspEffectKind {
        self.kind
    }
}

/// Takes two milliseconds of every block and leaves the signal alone.
struct Sleep;

impl DspEffect for Sleep {
    fn process(
        &mut self,
        _buffer: &mut [f32],
        _frames: usize,
        _channels: usize,
        _rate: u32,
        _sidechain: Option<acacia_audio_dsp::dsp::DspSidechain<'_>>,
    ) {
        std::thread::sleep(Duration::from_millis(2));
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, _index: usize, _value: acacia_audio_dsp::dsp::DspValue<'_>) -> bool {
        false
    }
    fn param(&self, _index: usize) -> Option<acacia_audio_dsp::dsp::DspValue<'_>> {
        None
    }
    fn params(&self) -> &'static [DspParam] {
        &[]
    }
    fn name(&self) -> &'static str {
        "Sleep"
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Custom
    }
}

const MASTER: BusId = BusId(0);

struct NamedScale {
    name: String,
    parameters: Vec<DspParam>,
    gain: f32,
    dropped: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for NamedScale {
    fn drop(&mut self) {
        self.dropped
            .store(true, std::sync::atomic::Ordering::Release);
    }
}

impl DspEffect for NamedScale {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _: u32,
        _sidechain: Option<acacia_audio_dsp::dsp::DspSidechain<'_>>,
    ) {
        for sample in &mut buffer[..frames * channels] {
            *sample *= self.gain;
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: acacia_audio_dsp::dsp::DspValue<'_>) -> bool {
        match acacia_audio_dsp::dsp::clamp_param(&self.parameters, index, value) {
            Some(value) => {
                self.gain = value;
                true
            }
            None => false,
        }
    }
    fn param(&self, index: usize) -> Option<acacia_audio_dsp::dsp::DspValue<'_>> {
        ((index == 0).then_some(self.gain)).map(Into::into)
    }
    fn params(&self) -> &[DspParam] {
        &self.parameters
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Custom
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
                parameters: vec![DspParam {
                    name: String::from("registered gain").into(),
                    kind: acacia_audio_dsp::dsp::DspParamKind::Float {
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

fn config() -> AudioConfig {
    AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        sample_rate: 1_000,
        ..Default::default()
    }
}

struct Harness {
    // Dropping the state stops every voice, the looped clip included.
    _audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Harness {
    /// The master bus playing a looped clip of ones at 1 kHz.
    fn new() -> Self {
        Self::with_layout(acacia_audio_core::SpeakerLayout::mono())
    }

    fn with_layout(layout: acacia_audio_core::SpeakerLayout) -> Self {
        let config = AudioConfig {
            mix_layout: Some(layout),
            ..config()
        };
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let mut audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(&audio, &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        // A live output hands the mixer the meters the engine renders into;
        // offline, the engine takes a graph on the mixer's meters instead,
        // as it does when the process runtime is re-entered.
        let graph = AudioMixer::reset_graph(
            &config,
            &mixer.resources,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        engine
            .apply_command(AudioCommand::SetBusGraph { graph })
            .unwrap();
        engine.drain_reclaims();
        let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1_000, 1, 4, 0.004);
        let looping = PlayOptions {
            looping: true,
            ..Default::default()
        };
        audio.play(&clip, &looping).unwrap();
        let mut harness = Self {
            _audio: audio,
            mixer,
            engine,
            receiver,
        };
        harness.drain();
        harness
    }

    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    /// The first sample of a four-frame block, after every pending command.
    fn render(&mut self) -> f32 {
        self.drain();
        let mut output = [0.0; 4];
        self.engine.render(&mut output, 4, 1, 1_000);
        self.engine.advance_clock(4);
        assert!(output.iter().all(|sample| *sample == output[0]));
        output[0]
    }

    fn add_scale(&mut self) -> EffectHandle {
        self.mixer
            .add_custom_effect(MASTER, |_, _, _| Scale::boxed())
            .unwrap()
    }
}

fn override_gain(value: f32) -> SnapshotData {
    SnapshotData {
        name: "override".into(),
        priority: 1,
        bus_volumes: Vec::new(),
        effect_params: vec![("Master".into(), 0, 0, value)],
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    }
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
    assert_eq!(h.mixer.effect_kind(slot), Some(DspEffectKind::Custom));
    assert_eq!(h.mixer.effect_count(MASTER).unwrap(), 1);
    let control = h.mixer.effect(slot).unwrap();
    assert_eq!(&control.parameters[..], Scale::PARAMS);
    assert_eq!(control.values.len(), 1);
    assert_eq!(
        control.values[0].borrowed(),
        acacia_audio_dsp::dsp::DspValue::Float(1.0)
    );
    assert_eq!(h.render(), 1.0);

    h.mixer.set_effect_param(slot, 0, 0.5).unwrap();
    assert_eq!(h.render(), 0.5);
    h.mixer.set_effect_param(slot, 0, 10.0).unwrap();
    assert_eq!(
        h.mixer
            .effect_param(slot, 0)
            .and_then(|value| value.float()),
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
    assert_eq!(replacement.slot, slot.slot, "the slot is free again");
    assert_ne!(replacement.generation, slot.generation);
}

#[test]
fn snapshots_override_a_custom_parameter_from_the_moment_it_is_installed() {
    let mut h = Harness::new();
    let slot = h.add_scale();
    h.mixer.register_snapshot(&override_gain(0.25)).unwrap();
    h.mixer.activate_snapshot("override", Fade::NONE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.render(), 0.25);
    h.mixer.set_effect_param(slot, 0, 2.0).unwrap();
    assert_eq!(h.render(), 0.25, "the snapshot holds the parameter");
    assert_eq!(
        h.mixer
            .effect_param(slot, 0)
            .and_then(|value| value.float()),
        Some(2.0)
    );

    // A replacement starts at the override before any snapshot update.
    h.mixer.remove_effect(slot).unwrap();
    let replacement = h.add_scale();
    assert_eq!(replacement.slot, slot.slot);
    assert_ne!(replacement.generation, slot.generation);
    assert_eq!(
        h.mixer
            .effect_param(slot, 0)
            .and_then(|value| value.float()),
        None
    );
    assert_eq!(
        h.mixer
            .effect_param(replacement, 0)
            .and_then(|value| value.float()),
        Some(1.0)
    );
    assert_eq!(h.render(), 0.25);

    h.mixer.deactivate_snapshot("override", Fade::NONE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.render(), 1.0);
}

#[test]
fn a_full_bus_an_unknown_bus_and_a_mislabelled_effect_are_refused() {
    let mut h = Harness::new();
    let mislabelled = h.mixer.add_custom_effect(MASTER, |_, _, _| {
        Box::new(Scale {
            gain: 1.0,
            kind: DspEffectKind::Gain,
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
            .add_custom_effect(BusId(99), |_, _, _| Scale::boxed()),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(h.receiver.is_empty());

    // Built-in and custom effects share the free-slot search.
    let gain = DspEffectConfig::Gain { gain_db: 0.0 };
    for expected in 0..8 {
        let slot = if expected % 2 == 0 {
            h.add_scale()
        } else {
            h.mixer.add_effect(MASTER, &gain).unwrap()
        };
        assert_eq!(slot.slot, expected);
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
    let mut h = Harness::new();
    let slot = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(Sleep))
        .unwrap();
    let unrendered = h.mixer.effect_cost(slot).unwrap();
    assert_eq!(
        (
            unrendered.avg_micros,
            unrendered.max_micros,
            unrendered.measurements
        ),
        (0, 0, 0)
    );
    let empty = EffectHandle { slot: 1, ..slot };
    assert_eq!(h.mixer.effect_cost(empty), None);

    h.render();
    let cost = h.mixer.effect_cost(slot).unwrap();
    assert!(cost.avg_micros >= 2_000, "{cost:?}");
    assert_eq!(
        cost.max_micros, cost.avg_micros,
        "the first block seeds both"
    );
    let diagnostics = h.engine.diagnostics();
    let bus_cost = h.mixer.bus(MASTER).unwrap().cost();
    assert!(bus_cost.exclusive.avg_micros >= cost.avg_micros);
    assert!(bus_cost.inclusive.avg_micros >= bus_cost.exclusive.avg_micros);
    assert!(diagnostics.render_avg_micros >= bus_cost.inclusive.avg_micros);
    assert!(
        diagnostics.render_avg_micros >= cost.avg_micros,
        "{diagnostics:?}"
    );
    assert_eq!(diagnostics.render_max_micros, diagnostics.render_avg_micros);
    assert_eq!(h.mixer.effect_cost(empty), None);

    h.mixer.set_effect_bypass(slot, true).unwrap();
    h.render();
    let bypassed = h.mixer.effect_cost(slot).unwrap();
    assert!(bypassed.avg_micros < cost.avg_micros, "{bypassed:?}");
    assert_eq!(bypassed.max_micros, cost.max_micros, "the peak holds");

    h.mixer.remove_effect(slot).unwrap();
    assert_eq!(h.mixer.effect_cost(slot), None);
    h.drain();
    let meter = &h.mixer.bus(MASTER).unwrap().meter;
    assert_eq!(
        meter.effects[slot.slot].cost.read(),
        CpuCost {
            window: cost.window + 1,
            ..Default::default()
        },
        "the next effect in the slot starts from zero"
    );
}

#[test]
fn an_installed_graph_starts_every_effect_cost_again() {
    let mut h = Harness::new();
    let slot = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(Sleep))
        .unwrap();
    h.render();
    let meter = Arc::clone(&h.mixer.bus(MASTER).unwrap().meter);
    let before_effect = meter.effects[slot.slot].cost.read();
    let before_bus = meter.exclusive_cost.read();
    assert!(before_effect.max_micros >= 2_000);

    // What re-entering the process runtime installs: the configured
    // effects, on the meters the control side already reads.
    let graph = AudioMixer::reset_graph(
        &config(),
        &h.mixer.resources,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    h.engine
        .apply_command(AudioCommand::SetBusGraph { graph })
        .unwrap();
    assert_eq!(
        meter.effects[slot.slot].cost.read(),
        CpuCost {
            window: before_effect.window + 1,
            ..Default::default()
        }
    );
    assert_eq!(
        meter.exclusive_cost.read(),
        CpuCost {
            window: before_bus.window + 1,
            ..Default::default()
        }
    );
    assert_eq!(
        meter.inclusive_cost.read(),
        CpuCost {
            window: before_bus.window + 1,
            ..Default::default()
        }
    );
}
