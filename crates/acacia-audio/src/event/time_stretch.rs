use super::parameter_value::invalid;
use super::{AudioEventId, AudioEvents, EventInstance, EventState, Instrument};
use crate::{AudioError, TimeStretchOptions, TimeStretchQuality};

pub(super) fn validate(
    instrument: &Instrument,
    options: TimeStretchOptions,
) -> Result<(), AudioError> {
    options.validate()?;
    match instrument {
        Instrument::Nested { .. } if options.quality != TimeStretchQuality::Balanced => Err(
            invalid("nested event processing quality belongs to its leaf events"),
        ),
        Instrument::Snapshot { .. } | Instrument::Command { .. }
            if options != TimeStretchOptions::default() =>
        {
            Err(invalid("this instrument has no audio to time stretch"))
        }
        _ => Ok(()),
    }
}

impl EventInstance {
    /// Desired local controls. Nested parent tempo multiplies this tempo and
    /// parent transposition adds semitones, clamped to the supported ranges.
    /// Processing quality always belongs to the leaf event.
    pub fn time_stretch(&self) -> TimeStretchOptions {
        self.time_stretch
    }

    pub(super) fn effective_time_stretch(&self) -> TimeStretchOptions {
        TimeStretchOptions {
            tempo: (self.time_stretch.tempo * self.inherited.tempo).clamp(0.25, 4.0),
            transpose_semitones: (self.time_stretch.transpose_semitones
                + self.inherited.transpose_semitones)
                .clamp(-24.0, 24.0),
            quality: self.time_stretch.quality,
        }
    }
}

impl AudioEvents {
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
