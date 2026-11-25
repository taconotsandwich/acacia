use acacia_audio_voice::voice::modulation::ModulatorInternal;

use acacia_audio_voice::voice::modulation::control::ModulatorActionInternal;

use super::effects::{BorrowedEffect, BorrowedEffectChain};
use super::{RecordedEffect, RecordedEffectChain, RecordedTimeStretch};
use acacia_audio_clock::EffectTarget;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::AudioCommand;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum RecordedPreparedCommand<
    E = RecordedEffect,
    C = Box<RecordedEffectChain>,
    P = Vec<acacia_audio_clock::AutomationPoint>,
    T = RecordedTimeStretch,
    M = Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
    R = Box<
        [Option<acacia_audio_voice::voice::modulation::Modulator>;
            acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    >,
> {
    ReplaceMidi {
        voice_id: VoiceId,
        sampler: M,
    },
    SetEffect {
        target: EffectTarget,
        slot: usize,
        effect: Option<E>,
        bypass: bool,
    },
    SetBusPreset {
        bus: acacia_audio_core::BusId,
        effects: C,
        sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
            acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
        modulators: R,
        send_capacity: usize,
    },
    SetVoicePreset {
        voice_id: VoiceId,
        effects: C,
        sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
            acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
        modulators: R,
        time_stretch: Option<T>,
    },
    SetVoiceTimeStretch {
        voice_id: VoiceId,
        options: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
        prepared: Option<T>,
    },
    SetAutomation {
        target: acacia_audio_clock::ClockAutomationTarget,
        points: P,
        prepared: Option<T>,
    },
    SetVoiceModulator {
        voice_id: VoiceId,
        slot: usize,
        modulator: Option<acacia_audio_voice::voice::modulation::Modulator>,
        initial_control: Option<acacia_audio_voice::voice::modulation::ModulatorAction>,
        prepared: Option<T>,
    },
}

pub(super) type BorrowedPrepared<'a> = RecordedPreparedCommand<
    BorrowedEffect<'a>,
    BorrowedEffectChain<'a>,
    &'a [acacia_audio_clock::AutomationPoint],
    super::source::BorrowedTimeStretch<'a>,
    acacia_audio_midi::sampler::recording::BorrowedMidiSampler<'a>,
    &'a [Option<acacia_audio_voice::voice::modulation::Modulator>;
            acacia_audio_voice::voice::modulation::MAX_MODULATORS],
>;

impl<'a> BorrowedPrepared<'a> {
    test_access! {
        pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
            let stretch =
                |prepared: &'a Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>| {
                    prepared
                        .as_deref()
                        .map(super::source::BorrowedTimeStretch::capture)
                        .transpose()
                        .ok()
                };
            Some(match command {
                AudioCommand::ReplaceMidi { voice_id, sampler } => Self::ReplaceMidi {
                    voice_id: *voice_id,
                    sampler: acacia_audio_midi::sampler::recording::BorrowedMidiSampler::capture(sampler),
                },
                AudioCommand::SetVoiceEffect {
                    voice_id,
                    slot,
                    effect,
                    bypass,
                } => Self::SetEffect {
                    target: EffectTarget::Voice(*voice_id),
                    slot: *slot,
                    bypass: *bypass,
                    effect: match effect {
                        Some(effect) => Some(BorrowedEffect::capture(effect)?),
                        None => None,
                    },
                },
                AudioCommand::SetBusEffect {
                    bus,
                    slot,
                    effect,
                    bypass,
                } => Self::SetEffect {
                    target: EffectTarget::Bus(*bus),
                    slot: *slot,
                    bypass: *bypass,
                    effect: match effect {
                        Some(effect) => Some(BorrowedEffect::capture(effect)?),
                        None => None,
                    },
                },
                AudioCommand::SetBusPreset {
                    bus,
                    effects,
                    sends,
                    modulators,
                    retired_sends,
                } => Self::SetBusPreset {
                    bus: *bus,
                    effects: BorrowedEffectChain::capture(effects)?,
                    sends: *sends,
                    modulators,
                    send_capacity: retired_sends.len(),
                },
                AudioCommand::SetVoicePreset {
                    voice_id,
                    effects,
                    sends,
                    modulators,
                    time_stretch,
                } => Self::SetVoicePreset {
                    voice_id: *voice_id,
                    effects: BorrowedEffectChain::capture(effects)?,
                    sends: *sends,
                    modulators,
                    time_stretch: stretch(time_stretch)?,
                },
                AudioCommand::SetVoiceTimeStretch {
                    voice_id,
                    options,
                    prepared,
                } => Self::SetVoiceTimeStretch {
                    voice_id: *voice_id,
                    options: *options,
                    prepared: stretch(prepared)?,
                },
                AudioCommand::SetAutomation {
                    target,
                    curve,
                    prepared,
                } => Self::SetAutomation {
                    target: *target,
                    points: curve.points(),
                    prepared: stretch(prepared)?,
                },
                AudioCommand::SetVoiceModulator {
                    voice_id,
                    slot,
                    modulator,
                    initial_control,
                    prepared,
                } => Self::SetVoiceModulator {
                    voice_id: *voice_id,
                    slot: *slot,
                    modulator: *modulator,
                    initial_control: *initial_control,
                    prepared: stretch(prepared)?,
                },
                _ => return None,
            })
        }
    }
}

impl RecordedPreparedCommand {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            let stretch = match self {
                Self::ReplaceMidi { sampler, .. } => {
                    sampler.validate(sampler.sample_rate())?;
                    None
                }
                Self::SetEffect { slot, effect, .. } => {
                    if *slot >= acacia_audio_effects::MAX_EFFECTS {
                        return Err(super::replay::invalid("effect slot is out of range"));
                    }
                    if let Some(effect) = effect {
                        effect.validate()?;
                    }
                    None
                }
                Self::SetBusPreset {
                    effects,
                    modulators,
                    sends,
                    send_capacity,
                    ..
                } => {
                    if *send_capacity
                        > acacia_audio_mixer::mixer::topology::MAX_CONFIG_SENDS
                            + acacia_audio_mixer::mixer::topology::MAX_DYNAMIC_SENDS
                    {
                        return Err(super::replay::invalid(
                            "bus preset send capacity exceeds routing limits",
                        ));
                    }
                    effects.validate()?;
                    for modulator in modulators.iter().flatten() {
                        modulator.validate_bus()?;
                    }
                    if sends
                        .iter()
                        .flatten()
                        .any(|send| !send.level.is_finite() || send.level < 0.0)
                    {
                        return Err(super::replay::invalid("invalid bus preset send level"));
                    }
                    None
                }
                Self::SetVoicePreset {
                    effects,
                    modulators,
                    time_stretch,
                    ..
                } => {
                    effects.validate()?;
                    for modulator in modulators.iter().flatten() {
                        modulator.validate()?;
                    }
                    time_stretch.as_ref()
                }
                Self::SetVoiceTimeStretch {
                    options, prepared, ..
                } => {
                    options.validate()?;
                    prepared.as_ref()
                }
                Self::SetAutomation {
                    target,
                    points,
                    prepared,
                } => {
                    target.validate_points(points)?;
                    if let acacia_audio_clock::ClockAutomationTarget::EffectParameter { effect, index } = target
                        && (effect.slot >= acacia_audio_effects::MAX_EFFECTS
                            || *index >= acacia_audio_effects::dsp::MAX_DSP_PARAMETERS)
                    {
                        return Err(super::replay::invalid(
                            "automation effect parameter is out of range",
                        ));
                    }
                    prepared.as_ref()
                }
                Self::SetVoiceModulator {
                    slot,
                    modulator,
                    initial_control,
                    prepared,
                    ..
                } => {
                    acacia_audio_voice::voice::modulation::control::validate_slot(*slot)?;
                    if let Some(modulator) = modulator {
                        modulator.validate()?;
                        if let Some(action) = initial_control {
                            action.validate(*modulator)?;
                        }
                    }
                    prepared.as_ref()
                }
            };
            if let Some(stretch) = stretch {
                stretch.validate()?;
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        rate: u32,
        schedule: &mut acacia_audio_clock::clock::deadline::ReplaySchedule,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<AudioCommand, AudioError> {
        self.validate()?;
        Ok(match self {
            Self::ReplaceMidi { voice_id, sampler } => AudioCommand::ReplaceMidi {
                voice_id,
                sampler: sampler.prepare(rate, schedule, memory)?,
            },
            Self::SetEffect {
                target,
                slot,
                effect,
                bypass,
            } => {
                let effect = effect.map(|effect| effect.prepare(memory)).transpose()?;
                match target {
                    EffectTarget::Bus(bus) => AudioCommand::SetBusEffect {
                        bus,
                        slot,
                        effect,
                        bypass,
                    },
                    EffectTarget::Voice(voice_id) => AudioCommand::SetVoiceEffect {
                        voice_id,
                        slot,
                        effect,
                        bypass,
                    },
                }
            }
            Self::SetBusPreset {
                bus,
                effects,
                sends,
                modulators,
                send_capacity,
            } => AudioCommand::SetBusPreset {
                bus,
                effects: (*effects).prepare(memory)?,
                sends,
                modulators: *modulators,
                retired_sends: acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
                    send_capacity,
                    memory,
                    |_| Ok(Default::default()),
                )?,
            },
            Self::SetVoicePreset {
                voice_id,
                effects,
                sends,
                modulators,
                time_stretch,
            } => AudioCommand::SetVoicePreset {
                voice_id,
                effects: (*effects).prepare(memory)?,
                sends,
                modulators: *modulators,
                time_stretch: time_stretch
                    .map(|prepared| prepared.prepare(memory))
                    .transpose()?,
            },
            Self::SetVoiceTimeStretch {
                voice_id,
                options,
                prepared,
            } => AudioCommand::SetVoiceTimeStretch {
                voice_id,
                options,
                prepared: prepared
                    .map(|prepared| prepared.prepare(memory))
                    .transpose()?,
            },
            Self::SetAutomation {
                target,
                points,
                prepared,
            } => AudioCommand::SetAutomation {
                target,
                curve: acacia_audio_clock::AutomationCurve::new(&points, memory)?,
                prepared: prepared
                    .map(|prepared| prepared.prepare(memory))
                    .transpose()?,
            },
            Self::SetVoiceModulator {
                voice_id,
                slot,
                modulator,
                initial_control,
                prepared,
            } => AudioCommand::SetVoiceModulator {
                voice_id,
                slot,
                modulator,
                initial_control,
                prepared: prepared
                    .map(|prepared| prepared.prepare(memory))
                    .transpose()?,
            },
        })
    }
}
