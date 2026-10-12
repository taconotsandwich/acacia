use super::instance::EventVoice;
use super::{AudioEvents, EventInstance, Instrument};
use crate::{AudioClip, AudioError, AudioMixer, AudioState, BeatClock};
use acacia_loader::{Handle, HandleState};

impl AudioEvents {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_layers(
        &mut self,
        instance: &mut EventInstance,
        audio: &mut AudioState,
        mixer: &AudioMixer,
        beat: &mut BeatClock,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        volume: f32,
        playback_rate: f32,
    ) -> Result<(), AudioError> {
        if instance.spawned != 0 || instance.paused() {
            return Ok(());
        }
        let Instrument::Layered { layers } = &instance.definition.instrument else {
            unreachable!()
        };
        let pending = instance
            .pending_layers
            .prepare_growth(layers.len() - instance.pending_layers.len(), &self.memory)?;
        instance.pending_layers.commit_growth(pending);
        while instance.pending_layers.len() < layers.len() {
            instance
                .pending_layers
                .push_reserved(resolve(&layers[instance.pending_layers.len()].clip)?);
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
        let bus = mixer
            .find_bus(instance.bus())
            .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
        let start = instance.scheduled_start(audio, beat)?;
        let seek = instance.seek.unwrap_or(0.0);
        let options = super::voice_options::EventVoiceOptions {
            time_stretch: self.effective_time_stretch(instance),
            bus,
            volume,
            playback_rate,
            seconds: seek,
            at: start,
            fade: instance.definition.fade_in,
        };
        let prepared =
            crate::memory::buffer::DspBuffer::try_from_fn(layers.len(), &self.memory, |index| {
                let clip = clips[index].as_ref().expect("every layer is loaded");
                Ok((
                    clip.as_ref(),
                    options.build(
                        instance,
                        clip,
                        Some(&layers[index]),
                        glam::Vec3::ZERO,
                        false,
                        &self.memory,
                    )?,
                ))
            })?;
        let sample = beat.clock_sample();
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, beat.sample_rate());
        let storage = instance.voices.prepare_growth(
            layers.len().saturating_sub(instance.voices.len()),
            &self.memory,
        )?;
        let (voices, group_start) = audio.play_event_group(&prepared, instance.key_off, ducking)?;
        instance.voices.commit_growth(storage);
        instance.voices.clear();
        for ((id, (_, options)), layer) in voices.into_iter().zip(prepared.iter()).zip(layers) {
            instance.voices.push_reserved(EventVoice {
                listeners: options.listeners,
                time_stretch: options.time_stretch,
                ducking_gain: ducking.target,
                layer_volume: layer.volume,
                layer_playback_rate: layer.playback_rate,
                sends: instance.sends,
                modulators: instance.modulators,
                id,
                monitor: audio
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
        instance.layer_start = Some(group_start);
        instance.start_at = None;
        instance.requested_start = None;
        instance.seek = None;
        instance.timeline = seek;
        instance.initial_markers_sent = false;
        Ok(())
    }
}
