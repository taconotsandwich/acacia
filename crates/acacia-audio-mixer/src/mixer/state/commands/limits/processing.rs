use acacia_audio_clock::clock::automation::control::ClockAutomationValidationInternal;

use acacia_audio_voice::voice::modulation::ModulatorInternal;

use acacia_audio_voice::voice::modulation::control::ModulatorActionInternal;

use super::*;
use acacia_audio_voice::voice::time_stretch::TimeStretchOptionsInternal;

impl MixerEngine {
    /// Automation, tempo processing and modulator checks.
    pub(super) fn command_exceeds_processing_limits(&self, command: &AudioCommand) -> bool {
        if let AudioCommand::SetAutomation {
            target,
            curve,
            prepared,
        } = command
        {
            return self.automation_exceeds_render_limits(*target, curve, prepared.as_deref());
        }
        if self.time_stretch_exceeds_render_limits(command)
            || self.modulation_exceeds_render_limits(command)
        {
            return true;
        }
        let modulators = match command {
            AudioCommand::PlayVoice { start, .. }
            | AudioCommand::PlayStream { start, .. }
            | AudioCommand::PlayGranular { start, .. }
            | AudioCommand::PlayMidi { start, .. }
            | AudioCommand::PlaySourceGraph { start, .. }
            | AudioCommand::PlayOscillator { start, .. } => Some(&start.modulators),
            AudioCommand::SetVoicePreset { modulators, .. } => Some(modulators),
            _ => None,
        };
        modulators.is_some_and(|values| values.iter().flatten().any(|m| m.validate().is_err()))
    }

    /// A curve must fit its target. A transposition curve on a voice without
    /// tempo processing carries the processor, prepared for the source it
    /// reads; any other curve carries none.
    fn automation_exceeds_render_limits(
        &self,
        target: acacia_audio_clock::ClockAutomationTarget,
        curve: &acacia_audio_clock::AutomationCurve,
        prepared: Option<&acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>,
    ) -> bool {
        if target.validate(curve).is_err() {
            return true;
        }
        let acacia_audio_clock::ClockAutomationTarget::VoiceTransposition(id) = target else {
            return prepared.is_some();
        };
        self.transposition_preparation_exceeds_limits(&id, curve.bounds().is_some(), prepared)
    }

    /// A modulator edit that transposes a voice without tempo processing
    /// carries the processor, prepared for the source it reads; any other
    /// edit carries none.
    fn modulation_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        match command {
            AudioCommand::SetVoiceModulator {
                voice_id,
                slot,
                modulator,
                initial_control,
                prepared,
            } => {
                if *slot >= acacia_audio_voice::voice::modulation::MAX_MODULATORS
                    || modulator.is_some_and(|m| m.validate().is_err())
                    || initial_control.is_some_and(|action| {
                        modulator.is_none_or(|value| action.validate(value).is_err())
                    })
                {
                    return true;
                }
                if modulator.is_some_and(|m| m.transposes()) {
                    self.transposition_preparation_exceeds_limits(
                        voice_id,
                        true,
                        prepared.as_deref(),
                    )
                } else {
                    prepared.is_some()
                }
            }
            AudioCommand::SetVoicePreset {
                voice_id,
                modulators,
                time_stretch,
                ..
            } => {
                if modulators.iter().flatten().any(|m| m.transposes()) {
                    self.transposition_preparation_exceeds_limits(
                        voice_id,
                        true,
                        time_stretch.as_deref(),
                    )
                } else {
                    time_stretch.is_some()
                }
            }
            _ => false,
        }
    }

    /// Transposition needs a clip or PCM stream voice. A voice without tempo
    /// processing takes the prepared processor when `required`; one with it
    /// takes none.
    fn transposition_preparation_exceeds_limits(
        &self,
        id: &VoiceId,
        required: bool,
        prepared: Option<&acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>,
    ) -> bool {
        let Some(voice) = self.pending_voice(id) else {
            return false;
        };
        if !matches!(
            voice.sample_source,
            VoiceSampleSource::Buffer(_) | VoiceSampleSource::Stream(_)
        ) {
            return true;
        }
        prepared.map_or_else(
            || required && voice.time_stretch.is_none(),
            |processor| {
                voice.time_stretch.is_some()
                    || processor.options.validate().is_err()
                    || processor.channels != usize::from(voice.clip_channels)
                    || processor.sample_rate != voice.clip_sample_rate
            },
        )
    }

    /// Tempo processing a command carries must be valid and prepared for the
    /// source it will read.
    fn time_stretch_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        match command {
            AudioCommand::SetVoiceTimeStretch {
                voice_id,
                options,
                prepared,
            } => {
                if options.validate().is_err() {
                    return true;
                }
                let Some(voice) = self.pending_voice(voice_id) else {
                    return false;
                };
                if !matches!(
                    voice.sample_source,
                    VoiceSampleSource::Buffer(_) | VoiceSampleSource::Stream(_)
                ) {
                    return true;
                }
                if let Some(processor) = &voice.time_stretch {
                    return options.quality != processor.options.quality || prepared.is_some();
                }
                prepared.as_ref().map_or(options.active(), |processor| {
                    processor.channels != usize::from(voice.clip_channels)
                        || processor.sample_rate != voice.clip_sample_rate
                        || processor.options != *options
                })
            }
            AudioCommand::PlayVoice {
                start,
                clip_channels,
                clip_sample_rate,
                ..
            } => start.time_stretch.as_ref().map_or_else(
                || start.modulators.iter().flatten().any(|m| m.transposes()),
                |processor| {
                    processor.options.validate().is_err()
                        || processor.channels != usize::from(*clip_channels)
                        || processor.sample_rate != *clip_sample_rate
                },
            ),
            AudioCommand::PlayStream { start, stream, .. } => {
                let stream = stream.monitor();
                start.time_stretch.as_ref().map_or_else(
                    || start.modulators.iter().flatten().any(|m| m.transposes()),
                    |processor| {
                        processor.options.validate().is_err()
                            || processor.channels != usize::from(stream.channels())
                            || processor.sample_rate != stream.sample_rate()
                    },
                )
            }
            AudioCommand::ReplaceStream {
                voice_id, stream, ..
            } => {
                let stream = stream.monitor();
                self.voice_or_scheduled(voice_id)
                    .and_then(|voice| voice.time_stretch.as_ref())
                    .is_some_and(|processor| {
                        processor.channels != usize::from(stream.channels())
                            || processor.sample_rate != stream.sample_rate()
                    })
            }
            AudioCommand::PlayGranular { start, .. }
            | AudioCommand::PlayMidi { start, .. }
            | AudioCommand::PlaySourceGraph { start, .. }
            | AudioCommand::PlayOscillator { start, .. } => {
                start.time_stretch.is_some()
                    || start.modulators.iter().flatten().any(|m| m.transposes())
            }
            _ => false,
        }
    }
}
