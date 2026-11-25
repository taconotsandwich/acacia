use super::instance::EventVoice;
use super::tick::{EventTick, VoiceControls};
use super::voice_options::EventVoiceOptions;
use super::{AudioEvents, EventInstance};
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::state::play::group::AudioStateInternal as _;
use acacia_audio_event_model::layer_crossfade::LayerCrossfadeInternal as _;
use acacia_audio_event_model::{EventLayer, Instrument};
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_voice::voice::group::MAX_GROUP_VOICES;
use acacia_loader::HandleState;

/// What the event's parameters do to one layer this tick, on top of its authored
/// volume and playback rate.
#[derive(Clone, Copy)]
pub(super) struct LayerControl {
    pub gain: f32,
    pub rate: f32,
}

impl LayerControl {
    pub const NONE: Self = Self {
        gain: 1.0,
        rate: 1.0,
    };
}

pub(super) type LayerControls = [LayerControl; MAX_GROUP_VOICES];

impl EventVoiceOptions {
    /// These options for a voice under `control`.
    pub(super) fn for_layer(&self, control: LayerControl) -> Self {
        Self {
            bus: self.bus,
            volume: self.volume * control.gain,
            playback_rate: self.playback_rate * control.rate,
            time_stretch: self.time_stretch,
            seconds: self.seconds,
            at: self.at.clone(),
            fade: self.fade,
        }
    }
}

impl AudioEvents {
    /// Each layer's crossfade and automation at the current parameter values.
    pub(super) fn layer_controls(&self, instance: &EventInstance) -> LayerControls {
        let mut controls = [LayerControl::NONE; MAX_GROUP_VOICES];
        let Instrument::Layered { layers } = &instance.definition.instrument else {
            return controls;
        };
        for (control, layer) in controls.iter_mut().zip(layers) {
            let Some(crossfade) = &layer.crossfade else {
                continue;
            };
            if let Some(value) = self.parameter_for(instance, &crossfade.parameter) {
                control.gain = crossfade.gain(value);
            }
        }
        for automation in &instance.definition.automation {
            match automation.target {
                AutomationTarget::LayerVolume { layer } => {
                    let value = self.evaluate_automation(instance, automation);
                    controls[usize::from(layer)].gain *= value.max(0.0);
                }
                AutomationTarget::LayerPlaybackRate { layer } => {
                    let value = self.evaluate_automation(instance, automation);
                    controls[usize::from(layer)].rate *= value.max(1.0 / 16.0);
                }
                _ => {}
            }
        }
        controls
    }

    /// Start the event's layers together once all of them have loaded: clip
    /// layers as one voice group, then one child per layer naming an event.
    pub(super) fn start_layers(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        layers: &[EventLayer],
        tick: &mut EventTick<'_>,
        controls: &VoiceControls,
    ) -> Result<(), AudioError> {
        if instance.spawned != 0 || instance.paused() {
            return Ok(());
        }
        let clip_layers = || {
            layers
                .iter()
                .enumerate()
                .filter(|(_, layer)| layer.event.is_none())
        };
        let clip_count = clip_layers().count();
        let pending = instance
            .pending_layers
            .prepare_growth(clip_count - instance.pending_layers.len(), &self.memory)?;
        instance.pending_layers.commit_growth(pending);
        for (_, layer) in clip_layers().skip(instance.pending_layers.len()) {
            instance
                .pending_layers
                .push_reserved((tick.resolve_clip)(&layer.clip)?);
        }
        let mut clips = [const { None }; acacia_audio_voice::voice::group::MAX_GROUP_VOICES];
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
        let options = EventVoiceOptions {
            time_stretch: self.effective_time_stretch(instance),
            bus,
            volume: controls.volume,
            playback_rate: controls.playback_rate,
            seconds: seek,
            at: start.clone(),
            fade: instance.entry_fade(),
        };
        let prepared = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            clip_count,
            &self.memory,
            |index| {
                let clip = clips[index].as_ref().expect("every layer is loaded");
                let (layer, entry) = clip_layers().nth(index).expect("every layer is loaded");
                Ok((
                    clip.as_ref(),
                    options.for_layer(controls.layers[layer]).build(
                        instance,
                        clip,
                        Some(entry),
                        glam::Vec3::ZERO,
                        false,
                        &self.memory,
                    )?,
                ))
            },
        )?;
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
        for ((id, (_, options)), (index, layer)) in voices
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
                layer: Some(index as u8),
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
