use super::parameter_value::invalid;
use super::{AudioEventId, AudioEvents, EventInstance, EventState, Instrument};
use crate::{AudioError, TimeStretchOptions, TimeStretchQuality};

pub(super) fn validate(
    instrument: &Instrument,
    options: TimeStretchOptions,
) -> Result<(), AudioError> {
    options.validate()?;
    match instrument {
        Instrument::Nested { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Dialogue(_)
            if options.quality != TimeStretchQuality::Balanced =>
        {
            Err(invalid(
                "nested event processing quality belongs to its leaf events",
            ))
        }
        Instrument::Snapshot { .. } | Instrument::Command { .. }
            if options != TimeStretchOptions::default() =>
        {
            Err(invalid("this instrument has no audio to time stretch"))
        }
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Programmer { .. }
        | Instrument::Switch(_)
        | Instrument::Playlist(_)
        | Instrument::MusicSwitch(_)
        | Instrument::Dialogue(_) => Ok(()),
    }
}

impl EventInstance {
    /// Desired local controls. Nested parent tempo multiplies this tempo and
    /// parent transposition adds semitones, clamped to the supported ranges.
    /// Parameter-driven transposition curves add to these controls during
    /// event updates without changing the returned base values.
    /// Processing quality always belongs to the leaf event.
    pub fn time_stretch(&self) -> TimeStretchOptions {
        self.time_stretch
    }
}

impl AudioEvents {
    pub(super) fn effective_time_stretch(&self, instance: &EventInstance) -> TimeStretchOptions {
        let transpose = f64::from(instance.time_stretch.transpose_semitones)
            + f64::from(instance.inherited.transpose_semitones)
            + instance
                .definition
                .automation
                .iter()
                .filter(|curve| curve.target == super::AutomationTarget::Transposition)
                .map(|curve| f64::from(self.evaluate_automation(instance, curve)))
                .sum::<f64>();
        TimeStretchOptions {
            tempo: (instance.time_stretch.tempo * instance.inherited.tempo).clamp(0.25, 4.0),
            transpose_semitones: transpose.clamp(-24.0, 24.0) as f32,
            quality: instance.time_stretch.quality,
        }
    }

    /// Update independent tempo and musical transposition for current and
    /// future voices. Updates retry when the render command queue is full.
    /// Choose quality before starting; it cannot change while an event runs.
    pub fn set_time_stretch(
        &mut self,
        id: AudioEventId,
        options: TimeStretchOptions,
    ) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        validate(&instance.definition.instrument, options)?;
        if options.quality != instance.time_stretch.quality
            && !matches!(instance.state, EventState::Created | EventState::Stopped)
        {
            return Err(invalid(
                "event processing quality cannot change while running",
            ));
        }
        instance.time_stretch = options;
        Ok(())
    }

    pub fn set_tempo(&mut self, id: AudioEventId, tempo: f32) -> Result<(), AudioError> {
        let options = self.instance_mut(id)?.time_stretch;
        self.set_time_stretch(id, TimeStretchOptions { tempo, ..options })
    }

    pub fn set_transpose_semitones(
        &mut self,
        id: AudioEventId,
        transpose_semitones: f32,
    ) -> Result<(), AudioError> {
        let options = self.instance_mut(id)?.time_stretch;
        self.set_time_stretch(
            id,
            TimeStretchOptions {
                transpose_semitones,
                ..options
            },
        )
    }
}
