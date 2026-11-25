use super::AudioEvents;
use super::{instance::EventInstance, instance::EventState};
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioNotice;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::instrument::InstrumentInternal as _;
mod layered;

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
        let Some(request) = instance.transition.take() else {
            self.update_progress_inner(id, instance, mixer, sample, rate, count, false);
            return;
        };
        let mut request = request;
        let start = request
            .start
            .as_ref()
            .and_then(|gate| gate.sample())
            .filter(|start| *start <= sample);
        let source_end = if request.overlaps() {
            request
                .progress
                .as_ref()
                .and_then(|progress| progress.fade_sample())
                .filter(|end| *end <= sample)
        } else {
            start
        };
        let had_previous = request.previous.is_some();
        if let Some(mut previous) = request.previous.take() {
            if request.start.is_some() {
                std::mem::swap(&mut instance.voices, &mut request.old);
            }
            instance.transition = previous.value.take();
            self.update_progress(
                id,
                instance,
                mixer,
                source_end.unwrap_or(sample),
                rate,
                count,
            );
            previous.value = instance.transition.take();
            request.previous = previous.value.is_some().then_some(previous);
            if request.start.is_some() {
                std::mem::swap(&mut instance.voices, &mut request.old);
            }
            if request.previous.is_some() {
                instance.transition = Some(request);
                return;
            }
        }
        let saved_seek = instance.seek;
        if request.immediate_cursor {
            instance.seek = Some(request.seconds);
        }
        if !had_previous && !request.old.is_empty() {
            instance.timeline_actions.before_sample = source_end;
            std::mem::swap(&mut instance.voices, &mut request.old);
            self.update_progress_inner(
                id,
                instance,
                mixer,
                source_end.unwrap_or(sample).min(sample),
                rate,
                count,
                true,
            );
            instance.timeline_actions.before_sample = None;
            std::mem::swap(&mut instance.voices, &mut request.old);
        } else if !had_previous && request.start.is_none() {
            self.update_progress_inner(id, instance, mixer, sample, rate, count, true);
        }
        instance.seek = saved_seek;
        if let Some(start) = start {
            instance
                .retiring
                .extend_reserved(request.instrument_voice.take());
            if request.overlaps() {
                instance.retiring.extend_reserved(
                    request
                        .old
                        .into_iter()
                        .filter(|voice| !voice.monitor.read().state.is_terminal()),
                );
            }
            instance.timeline = request.seconds;
            instance.last_sample = Some(start);
            instance.start_at = Some(start.into());
            instance.layer_start = request.start;
            instance.played_seconds = 0.0;
            instance.initial_markers_sent = false;
            self.update_progress_inner(id, instance, mixer, sample, rate, count, false);
        } else if request.start.as_ref().is_some_and(|gate| gate.cancelled())
            && instance
                .voices
                .iter()
                .all(|voice| voice.monitor.read().state.is_terminal())
        {
            instance.retiring.extend_reserved(
                request
                    .instrument_voice
                    .take()
                    .filter(|voice| !voice.monitor.read().state.is_terminal()),
            );
            // A superseding renderer command inherits the original source if
            // this destination never started. Carry that same source forward
            // for timeline progress, controls, and cancellation ownership.
            if request.overlaps()
                || request.start.as_ref().is_some_and(|gate| {
                    matches!(
                        gate.state(),
                        acacia_audio_voice::voice::group::GroupStartState::Cancelled
                    )
                })
            {
                instance.voices = request.old;
            }
        } else {
            instance.transition = Some(request);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_progress_inner(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        mixer: &AudioMixer,
        sample: u64,
        rate: f64,
        count: u32,
        track_seek_source: bool,
    ) {
        if matches!(instance.definition.instrument, Instrument::Layered { .. })
            && instance.seek.is_some()
            && !track_seek_source
        {
            instance.last_sample = Some(sample);
            return;
        }
        if let Some(start) = &instance.layer_start {
            instance.start_at = start.sample().map(Into::into);
        }
        let delta = if instance.definition.instrument.timeline_follows_output() {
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
            let mut bus = mixer.find_bus(instance.bus());
            let mut paused = instance.paused();
            while let Some(id) = bus {
                let Some(control) = mixer.buses().iter().find(|bus| bus.id == id) else {
                    break;
                };
                paused |= control.paused;
                bus = control.parent;
            }
            let frames = instance
                .start_at
                .as_ref()
                .filter(|_| !paused)
                .map_or(0, |start| {
                    endpoint.saturating_sub(last.max(start.dsp_sample()))
                });
            let elapsed = frames as f64 / rate;
            if matches!(instance.definition.instrument, Instrument::Layered { .. }) {
                let emit_notices = instance.seek.is_none();
                self.advance_layered_timeline(id, instance, frames, endpoint, rate, emit_notices);
            } else {
                instance.timeline += elapsed;
                self.emit_markers(id, instance, previous, endpoint, rate);
            }
            instance.played_seconds += elapsed;
            elapsed
        } else {
            let mut played = instance.played_seconds;
            for voice in &mut instance.voices {
                if instance.seek.is_none() || track_seek_source {
                    instance.timeline = voice.monitor.position_seconds();
                }
                played = voice.monitor.played_seconds();
                while let Some(marker) = voice.monitor.poll_marker() {
                    if instance
                        .timeline_actions
                        .before_sample
                        .is_some_and(|end| marker.dsp_sample >= end)
                    {
                        continue;
                    }
                    let action = (marker.index as usize)
                        .checked_sub(instance.definition.timeline.markers.len());
                    if let Some(action) = action {
                        if instance.seek.is_none() {
                            instance.timeline_actions.push(action, marker.dsp_sample);
                        }
                    } else {
                        self.notices.push(AudioNotice::Marker {
                            event: id,
                            marker: marker.index,
                            dsp_sample: marker.dsp_sample,
                        });
                    }
                }
                let dropped = voice.monitor.dropped_markers();
                if dropped > voice.dropped_markers
                    && !instance.definition.timeline.actions.is_empty()
                {
                    instance.timeline_actions.lost_markers();
                }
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
