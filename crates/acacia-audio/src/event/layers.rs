use super::instance::EventVoice;
use super::tick::EventTick;
use super::{AudioEventId, AudioEvents, EventInstance, EventLayer};
use crate::AudioError;
use acacia_loader::HandleState;

impl AudioEvents {
    /// Start the event's layers together once all of them have loaded: clip
    /// layers as one voice group, then one child per layer naming an event.
    pub(super) fn start_layers(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        layers: &[EventLayer],
        tick: &mut EventTick<'_>,
        volume: f32,
        playback_rate: f32,
    ) -> Result<(), AudioError> {
        if instance.spawned != 0 || instance.paused() {
            return Ok(());
        }
        let clip_layers = || layers.iter().filter(|layer| layer.event.is_none());
        let clip_count = clip_layers().count();
        let pending = instance
            .pending_layers
            .prepare_growth(clip_count - instance.pending_layers.len(), &self.memory)?;
        instance.pending_layers.commit_growth(pending);
        for layer in clip_layers().skip(instance.pending_layers.len()) {
            instance
                .pending_layers
                .push_reserved((tick.resolve_clip)(&layer.clip)?);
        }
        let mut clips = [const { None }; crate::command::MAX_GROUP_VOICES];
        for (slot, handle) in clips.iter_mut().zip(&instance.pending_layers) {
            if matches!(handle.state(), HandleState::Missing | HandleState::Failed) {
                return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                    || "layer clip is missing".into(),
                    |error| error.to_string(),
                )));
            }
            let Some(clip) = handle.get() else {
                return Ok(());
            };
            *slot = Some(clip);
        }
        let Some(events) = self.load_layer_events(instance, layers, tick)? else {
            return Ok(());
        };
        let bus = tick
            .mixer
            .find_bus(instance.bus())
            .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
        let start = instance.scheduled_start(tick.audio, tick.beat)?;
        let seek = instance.seek.unwrap_or(0.0);
        let options = super::voice_options::EventVoiceOptions {
            time_stretch: self.effective_time_stretch(instance),
            bus,
            volume,
            playback_rate,
            seconds: seek,
            at: start.clone(),
            fade: instance.entry_fade(),
        };
        let prepared =
            crate::memory::buffer::DspBuffer::try_from_fn(clip_count, &self.memory, |index| {
                let clip = clips[index].as_ref().expect("every layer is loaded");
                Ok((
                    clip.as_ref(),
                    options.build(
                        instance,
                        clip,
                        clip_layers().nth(index),
                        glam::Vec3::ZERO,
                        false,
                        &self.memory,
                    )?,
                ))
            })?;
        let sample = tick.beat.clock_sample();
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, tick.beat.sample_rate());
        let storage = instance.voices.prepare_growth(
            clip_count.saturating_sub(instance.voices.len()),
            &self.memory,
        )?;
        let children = instance
            .nested
            .children
            .layers
            .prepare_growth(layers.len() - clip_count, &self.memory)?;
        let group = if clip_count == 0 {
            None
        } else {
            Some(
                tick.audio
                    .play_event_group(&prepared, instance.key_off, ducking)?,
            )
        };
        instance.voices.commit_growth(storage);
        instance.nested.children.layers.commit_growth(children);
        instance.voices.clear();
        let (voices, group_start) =
            group.map_or((None, None), |(voices, start)| (Some(voices), Some(start)));
        for ((id, (_, options)), layer) in voices
            .into_iter()
            .flatten()
            .zip(prepared.iter())
            .zip(clip_layers())
        {
            instance.voices.push_reserved(EventVoice {
                listeners: options.listeners,
                time_stretch: options.time_stretch,
                ducking_gain: ducking.target,
                layer_volume: layer.volume,
                layer_playback_rate: layer.playback_rate,
                sends: instance.sends,
                modulators: instance.modulators,
                id,
                monitor: tick
                    .audio
                    .voice_monitor(id)
                    .expect("accepted layer has a monitor"),
                volume: options.volume,
                playback_rate: options.playback_rate,
                paused: instance.paused(),
                stop_sent: false,
                key_off_sent: instance.key_off,
                dropped_markers: 0,
                placement: options.placement,
                offset: glam::Vec3::ZERO,
            });
        }
        instance.spawned = 1;
        // Without a voice group nothing reports when output began.
        instance.start_at = group_start.is_none().then(|| start.clone());
        instance.layer_start = group_start;
        instance.requested_start = None;
        instance.seek = None;
        instance.timeline = seek;
        instance.initial_markers_sent = false;
        let result = self.start_layer_children(id, instance, layers, events, &start);
        instance.nested.entry_fade = None;
        result
    }
}
