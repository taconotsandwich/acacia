use super::instance::{AudioEventId, EventInstance, EventState};
use super::{AudioEvents, AudioNotice, Instrument};
use crate::AudioMixer;

impl AudioEvents {
    pub(super) fn update_progress(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        mixer: &AudioMixer,
        sample: u64,
        rate: f64,
        count: u32,
    ) {
        if matches!(instance.definition.instrument, Instrument::Layered { .. })
            && instance.seek.is_some()
        {
            instance.last_sample = Some(sample);
            return;
        }
        if let Some(start) = &instance.layer_start {
            instance.start_sample = start.sample();
        }
        let delta = if matches!(
            instance.definition.instrument,
            Instrument::Scatterer { .. } | Instrument::Layered { .. }
        ) {
            // Multiple clips have independent pitched playheads. Their shared
            // timeline follows output time, including gaps between emissions.
            let last = instance.last_sample.replace(sample).unwrap_or(sample);
            let previous = instance.timeline;
            let complete = instance.spawned >= count
                || instance.key_off
                || instance.state == EventState::Stopping;
            let endpoint = if complete
                && !instance.voices.is_empty()
                && instance
                    .voices
                    .iter()
                    .all(|voice| voice.monitor.read().state.is_terminal())
            {
                instance
                    .voices
                    .iter()
                    .map(|voice| voice.monitor.read().dsp_sample)
                    .max()
                    .unwrap_or(sample)
                    .min(sample)
            } else {
                sample
            };
            let mut bus = mixer.find_bus(&instance.definition.bus);
            let mut paused = instance.paused();
            while let Some(id) = bus {
                let Some(control) = mixer.buses().iter().find(|bus| bus.id == id) else {
                    break;
                };
                paused |= control.paused;
                bus = control.parent;
            }
            if let Some(start) = instance.start_sample.filter(|_| !paused) {
                instance.timeline += endpoint.saturating_sub(last.max(start)) as f64 / rate;
            }
            self.emit_markers(id, instance, previous, endpoint, rate);
            instance.played_seconds += instance.timeline - previous;
            instance.timeline - previous
        } else {
            let mut played = instance.played_seconds;
            for voice in &mut instance.voices {
                if instance.seek.is_none() {
                    instance.timeline = voice.monitor.position_seconds();
                }
                played = voice.monitor.played_seconds();
                while let Some(marker) = voice.monitor.poll_marker() {
                    self.notices.push(AudioNotice::Marker {
                        event: id,
                        marker: marker.index,
                        dsp_sample: marker.dsp_sample,
                    });
                }
                let dropped = voice.monitor.dropped_markers();
                self.notices
                    .record_dropped(dropped.saturating_sub(voice.dropped_markers));
                voice.dropped_markers = dropped;
            }
            let delta = (played - instance.played_seconds).max(0.0);
            instance.played_seconds = played;
            delta
        };
        if matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            instance.state = if instance.voices.iter().any(|voice| {
                voice.monitor.sustaining() && !voice.monitor.read().state.is_terminal()
            }) {
                EventState::Sustaining
            } else {
                EventState::Playing
            };
        }
        for value in &mut instance.parameters {
            value.advance(delta as f32);
        }
    }
}
