use super::{AudioMixer, MixerParts};
use crate::fixture::MixerFixture;
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{
    AudioBusId, AudioMemory, AudioSpeakerLayout, AudioVoiceId, PreparedMixMatrix, PreparedResampleHistory,
};
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::{
    effects::AudioEffectKind, effects::AudioEffectParameterInfo, effects::AudioEffectProcessor,
};
use acacia_audio_mixer::command::{AudioCommand, VoiceStart};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::voice::source::VoiceSource;
use std::{sync::Arc, time::Duration};

/// Multiplies the signal by its one parameter.
#[cfg(test)]
pub(crate) struct Scale {
    pub(crate) gain: f32,
    pub(crate) kind: AudioEffectKind,
}

#[cfg(test)]
impl Scale {
    pub(crate) const PARAMS: &'static [AudioEffectParameterInfo] =
        &[AudioEffectParameterInfo::new("gain", 0.0, 4.0, 1.0)];

    pub(crate) fn boxed() -> Box<dyn AudioEffectProcessor> {
        Box::new(Self {
            gain: 1.0,
            kind: AudioEffectKind::Custom,
        })
    }
}

#[cfg(test)]
impl AudioEffectProcessor for Scale {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _rate: u32,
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
        match acacia_audio_effects::effects::clamp_param(Self::PARAMS, index, value) {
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
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        "Scale"
    }
    fn kind(&self) -> AudioEffectKind {
        self.kind
    }
}

/// Takes two milliseconds of every block and leaves the signal alone.
struct Sleep {
    measured: bool,
}

impl AudioEffectProcessor for Sleep {
    fn process(
        &mut self,
        _buffer: &mut [f32],
        _frames: usize,
        _channels: usize,
        _rate: u32,
        _sidechain: Option<acacia_audio_effects::effects::AudioEffectSidechain<'_>>,
    ) {
        if self.measured {
            std::thread::sleep(Duration::from_millis(2));
        } else {
            acacia_audio_effects::cost::testing::advance(Duration::from_millis(2));
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(
        &mut self,
        _index: usize,
        _value: acacia_audio_effects::effects::AudioEffectParameterValue<'_>,
    ) -> bool {
        false
    }
    fn param(&self, _index: usize) -> Option<acacia_audio_effects::effects::AudioEffectParameterValue<'_>> {
        None
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        &[]
    }
    fn name(&self) -> &'static str {
        "Sleep"
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
}

pub const MASTER: AudioBusId = AudioBusId::MASTER;

pub fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::mono()),
        sample_rate: 1_000,
        ..Default::default()
    }
}

/// A snapshot that overrides the first parameter of the master bus's first
/// effect.
pub fn override_gain(value: f32) -> AudioSnapshot {
    AudioSnapshot {
        name: "override".into(),
        priority: 1,
        bus_volumes: Vec::new(),
        effect_params: vec![("Master".into(), 0, 0, value)],
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    }
}

pub struct Harness<H: ControlHost = MixerHost> {
    pub mixer: AudioMixer<H>,
    pub engine: MixerEngine,
    pub receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Harness {
    /// The master bus playing a looped clip of ones at 1 kHz.
    pub(crate) fn new() -> Self {
        let config = config();
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let fixture = MixerFixture::new(sender, &config);
        let mut harness = Self::from_parts(fixture.parts(), receiver, &config);
        let memory = AudioMemory::default();
        let mono = AudioSpeakerLayout::mono();
        harness
            .engine
            .apply_command(AudioCommand::PlayVoice {
                voice_id: AudioVoiceId::from_raw(1),
                source: VoiceSource::Buffer,
                clip_data: Arc::from([1.0; 4]),
                clip_sample_rate: 1_000,
                clip_channels: 1,
                start: VoiceStart {
                    resample_history: PreparedResampleHistory::new(1, &memory).unwrap(),
                    default_mix_matrix: Some(PreparedMixMatrix::for_layouts(&mono, &mono, &memory).unwrap()),
                    looping: true,
                    loop_region: Some(0..4),
                    ..Default::default()
                },
            })
            .unwrap();
        harness.drain();
        harness
    }
}

impl<H: ControlHost> Harness<H> {
    /// A mixer built from `parts` and an engine rendering its graph.
    pub fn from_parts(
        parts: MixerParts<'_, H>,
        receiver: crossbeam_channel::Receiver<AudioCommand>,
        config: &AudioMixerSettings,
    ) -> Self {
        let clock = Arc::clone(&parts.clock);
        let mixer = AudioMixer::new(parts, config).unwrap();
        let mut engine = MixerEngine::new_from_config(config);
        engine.clock = clock;
        // A live output hands the mixer the meters the engine renders into;
        // offline, the engine takes a graph on the mixer's meters instead,
        // as it does when the process runtime is re-entered.
        let graph = AudioMixer::<H>::reset_graph(config, &mixer.resources, &AudioMemory::default()).unwrap();
        engine.apply_command(AudioCommand::SetBusGraph { graph }).unwrap();
        engine.drain_reclaims();
        Self {
            mixer,
            engine,
            receiver,
        }
    }

    pub fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    /// The first sample of a four-frame block, after every pending command.
    pub fn render(&mut self) -> f32 {
        self.drain();
        let mut output = [0.0; 4];
        self.engine.render(&mut output, 4, 1, 1_000);
        self.engine.advance_clock(4);
        assert!(output.iter().all(|sample| *sample == output[0]));
        output[0]
    }

    #[cfg(test)]
    pub(crate) fn add_scale(&mut self) -> AudioEffect {
        self.mixer.add_custom_effect(MASTER, |_, _, _| Scale::boxed()).unwrap()
    }
}

pub struct EffectMeasurements {
    pub effect: CpuCost,
    pub bypassed: CpuCost,
}

pub fn mix_and_effect_costs(measured: bool) -> EffectMeasurements {
    let run = || {
        let mut h = Harness::new();
        let slot = h
            .mixer
            .add_custom_effect(MASTER, |_, _, _| Box::new(Sleep { measured }))
            .unwrap();
        let unrendered = h.mixer.effect_cost(slot).unwrap();
        assert_eq!(
            (unrendered.avg_micros, unrendered.max_micros, unrendered.measurements),
            (0, 0, 0)
        );
        let empty = AudioEffect::from_parts(slot.target_kind(), 1, slot.generation());
        assert_eq!(h.mixer.effect_cost(empty), None);

        h.render();
        let cost = h.mixer.effect_cost(slot).unwrap();
        if !measured {
            assert_eq!(cost.avg_micros, 2_000);
        }
        assert_eq!(cost.max_micros, cost.avg_micros, "the first block seeds both");
        let diagnostics = h.engine.diagnostics();
        let bus_cost = h.mixer.bus(MASTER).unwrap().cost();
        assert!(bus_cost.exclusive.avg_micros >= cost.avg_micros);
        assert!(bus_cost.inclusive.avg_micros >= bus_cost.exclusive.avg_micros);
        assert!(diagnostics.render_avg_micros >= bus_cost.inclusive.avg_micros);
        assert!(diagnostics.render_avg_micros >= cost.avg_micros, "{diagnostics:?}");
        assert_eq!(diagnostics.render_max_micros, diagnostics.render_avg_micros);
        assert_eq!(h.mixer.effect_cost(empty), None);

        h.mixer.set_effect_bypass(slot, true).unwrap();
        h.render();
        let bypassed = h.mixer.effect_cost(slot).unwrap();
        if !measured {
            assert_eq!(bypassed.avg_micros, 1_875);
            assert_eq!(bypassed.max_micros, cost.max_micros, "the peak holds");
        }

        h.mixer.remove_effect(slot).unwrap();
        assert_eq!(h.mixer.effect_cost(slot), None);
        h.drain();
        let meter = &h.mixer.bus(MASTER).unwrap().meter;
        assert_eq!(
            meter.effects[slot.slot()].cost.read(),
            CpuCost {
                window: cost.window + 1,
                ..Default::default()
            },
            "the next effect in the slot starts from zero"
        );
        EffectMeasurements { effect: cost, bypassed }
    };
    if measured {
        run()
    } else {
        acacia_audio_effects::cost::testing::with_clock(run)
    }
}

pub fn graph_resets(measured: bool) -> u64 {
    let run = || {
        let mut h = Harness::new();
        let slot = h
            .mixer
            .add_custom_effect(MASTER, |_, _, _| Box::new(Sleep { measured }))
            .unwrap();
        h.render();
        let meter = Arc::clone(&h.mixer.bus(MASTER).unwrap().meter);
        let before_effect = meter.effects[slot.slot()].cost.read();
        let before_bus = meter.exclusive_cost.read();
        if !measured {
            assert_eq!(before_effect.max_micros, 2_000);
        }

        // What re-entering the process runtime installs: the configured
        // effects, on the meters the control side already reads.
        let graph =
            AudioMixer::<MixerHost>::reset_graph(&config(), &h.mixer.resources, &AudioMemory::default()).unwrap();
        h.engine.apply_command(AudioCommand::SetBusGraph { graph }).unwrap();
        assert_eq!(
            meter.effects[slot.slot()].cost.read(),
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
        before_effect.max_micros
    };
    if measured {
        run()
    } else {
        acacia_audio_effects::cost::testing::with_clock(run)
    }
}
