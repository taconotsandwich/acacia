use super::instance::EventVoice;
use super::music::EventJump;
use super::transition_storage::{PreparedLayer, PreviousTransition};
use super::{AudioEvents, EventInstance, EventState};
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Fade;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_clock::{Quantization, ScheduledTime};
use acacia_audio_core::AudioError;
use acacia_audio_device::event::transition::TransitionDestinationInternal as _;
use acacia_audio_device::state::play::transition::AudioStateInternal as _;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_device::{EventTransition, Instrument};
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_loader::{Handle, HandleState};
use std::sync::Arc;

pub(super) struct PendingTransition {
    pub cancel_requested: bool,
    pub progress: Option<Arc<acacia_audio_mixer::event::transition_status::TransitionProgress>>,
    pub previous: Option<Box<PreviousTransition>>,
    pub seconds: f64,
    pub quantization: Quantization,
    pub fade: Fade,
    pub late_policy: TransitionLatePolicy,
    pub at: Option<ScheduledTime>,
    pub start: Option<Arc<acacia_audio_mixer::voice::group::GroupStart>>,
    pub old: acacia_audio_core::memory::vector::DspVec<EventVoice>,
    pub instrument: Option<Arc<PreparedLayer>>,
    pub bridge_seconds: Option<f64>,
    pub pending_instrument: Option<Handle<acacia_audio_core::AudioClip>>,
    pub instrument_voice: Option<EventVoice>,
    pub immediate_cursor: bool,
    /// Set when the destination is another event, which plays this request out
    /// by itself and never reaches `prepare_transition`.
    pub event: Option<EventJump>,
}

impl PendingTransition {
    pub fn new(
        seconds: f64,
        quantization: Quantization,
        fade: Fade,
        late_policy: TransitionLatePolicy,
        immediate_cursor: bool,
        instrument: Option<Arc<PreparedLayer>>,
        bridge_seconds: Option<f64>,
    ) -> Self {
        Self {
            cancel_requested: false,
            progress: None,
            previous: None,
            seconds,
            quantization,
            fade,
            late_policy,
            at: None,
            start: None,
            old: Default::default(),
            instrument,
            bridge_seconds,
            pending_instrument: None,
            instrument_voice: None,
            immediate_cursor,
            event: None,
        }
    }

    pub fn source_voices_mut(&mut self) -> impl Iterator<Item = &mut EventVoice> {
        let mut pending = Some(self);
        let mut voices = None;
        std::iter::from_fn(move || {
            loop {
                if let Some(voice) = voices.as_mut().and_then(Iterator::next) {
                    return Some(voice);
                }
                let request = pending.take()?;
                voices = Some(
                    request
                        .old
                        .iter_mut()
                        .chain(request.instrument_voice.iter_mut()),
                );
                pending = request
                    .previous
                    .as_deref_mut()
                    .map(|previous| &mut **previous);
            }
        })
    }

    fn retained_voice_count(&self) -> usize {
        self.old.len()
            + usize::from(self.instrument_voice.is_some())
            + self
                .previous
                .as_ref()
                .map_or(0, |previous| previous.retained_voice_count())
    }

    pub fn overlaps(&self) -> bool {
        !self.immediate_cursor && (self.fade.seconds > 0.0 || self.bridge_seconds.is_some())
    }

    pub fn bridge_frames(&self, rate: u32) -> Option<u64> {
        self.bridge_seconds
            .map(|seconds| (seconds * f64::from(rate)).ceil().min(u64::MAX as f64) as u64)
    }

    pub fn planned_destination(&self, rate: u32) -> Option<u64> {
        self.at.as_ref().map(|at| {
            at.dsp_sample()
                .saturating_add(self.bridge_frames(rate).unwrap_or(0))
        })
    }
}

impl AudioEvents {
    /// Trigger an authored transition while its source region and conditions
    /// match. A later request supersedes the pending jump. None uses the authored
    /// late-stream policy; an explicit policy overrides it for this request.
    pub fn trigger_transition(
        &mut self,
        id: AudioEventId,
        name: &str,
        late_policy: Option<TransitionLatePolicy>,
    ) -> Result<(), AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))?;
        if let Some(child) = instance.nested.children.current {
            return self.trigger_transition(child, name, late_policy);
        }
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            return Err(invalid("transitions require a playing event"));
        }
        let (index, transition) = instance
            .definition
            .timeline
            .transitions
            .iter()
            .enumerate()
            .find(|(_, transition)| transition.name == name)
            .ok_or_else(|| invalid("unknown transition"))?;
        if !self.transition_matches(instance, transition) {
            return Err(invalid(
                "transition source region or conditions do not match",
            ));
        }
        let seconds = transition
            .destination
            .resolve(&instance.definition.timeline)?;
        let mut request = PendingTransition::new(
            seconds,
            transition.quantization,
            transition.fade,
            late_policy.unwrap_or(transition.late_policy),
            false,
            PreparedLayer::copy(transition.instrument.as_ref(), &self.memory)?,
            transition.bridge_seconds,
        );
        request.event = EventJump::of(index, transition);
        let memory = self.memory.clone();
        let instance = self.instance_mut(id)?;
        Self::request_transition(instance, request, &memory)
    }

    pub(super) fn request_transition(
        instance: &mut EventInstance,
        mut request: PendingTransition,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<(), AudioError> {
        if let Some(jump) = instance
            .transition
            .as_mut()
            .and_then(|previous| previous.event.as_mut())
        {
            if jump.stop_sent() {
                return Err(invalid(
                    "the source already stops at a scheduled event transition",
                ));
            }
            if let Some(held) = jump.take_held() {
                instance.music.superseded = Some(held);
            }
        }
        let storage = instance
            .transition
            .as_ref()
            .filter(|previous| previous.start.is_some())
            .map(|_| PreviousTransition::reserve(memory))
            .transpose()?;
        if let Some(previous) = instance.transition.take() {
            request.previous = if previous.start.is_some() {
                Some(PreviousTransition::new(
                    previous,
                    storage.expect("admitted predecessor"),
                ))
            } else {
                previous.previous
            };
        }
        instance.last_transition = Some(
            acacia_audio_mixer::event::transition_status::TransitionObservation {
                status: acacia_audio_mixer::event::transition_status::TransitionStatus {
                    cancellation_requested: false,
                    phase: acacia_audio_mixer::event::transition_status::TransitionPhase::Preparing,
                    late_policy: request.late_policy,
                    destination_seconds: request.seconds,
                    start_sample: None,
                },
                progress: None,
            },
        );
        instance.transition = Some(request);
        Ok(())
    }

    fn transition_matches(&self, instance: &EventInstance, transition: &EventTransition) -> bool {
        let in_region = transition.source_region.as_ref().is_none_or(|name| {
            instance
                .definition
                .timeline
                .regions
                .iter()
                .find(|region| region.name == *name)
                .is_some_and(|region| {
                    instance.timeline >= f64::from(region.start)
                        && instance.timeline < f64::from(region.end)
                })
        });
        in_region
            && transition.conditions.iter().all(|condition| {
                self.parameter_for(instance, &condition.parameter)
                    .is_some_and(|value| value >= condition.min && value <= condition.max)
            })
    }

    pub(super) fn evaluate_transitions(
        &self,
        instance: &mut EventInstance,
    ) -> Result<(), AudioError> {
        if instance.paused() {
            return Ok(());
        }
        let mut selected = None;
        for (index, transition) in instance.definition.timeline.transitions.iter().enumerate() {
            let matched = transition.automatic && self.transition_matches(instance, transition);
            if matched && !instance.transition_matches[index] && selected.is_none() {
                selected = Some(index);
            }
            instance.transition_matches[index] = matched;
        }
        if instance.transition.is_some() {
            return Ok(());
        }
        if let Some(index) = selected {
            let definition = Arc::clone(&instance.definition);
            let transition = &definition.timeline.transitions[index];
            let seconds = transition
                .destination
                .resolve(&definition.timeline)
                .expect("validated destination");
            let mut request = PendingTransition::new(
                seconds,
                transition.quantization,
                transition.fade,
                transition.late_policy,
                false,
                PreparedLayer::copy(transition.instrument.as_ref(), &self.memory)?,
                transition.bridge_seconds,
            );
            request.event = EventJump::of(index, transition);
            Self::request_transition(instance, request, &self.memory)?;
        }
        Ok(())
    }

    /// Refuse a pending request whose boundary or destination cannot be reached.
    /// The source keeps playing and the event reports why.
    pub(super) fn reject_transition(instance: &mut EventInstance, error: &AudioError) {
        if let Some(observation) = &mut instance.last_transition {
            observation.status.phase =
                acacia_audio_mixer::event::transition_status::TransitionPhase::Rejected;
        }
        instance.error = Some(error.to_string());
        instance.transition = instance
            .transition
            .take()
            .and_then(|mut request| request.previous.take())
            .and_then(|mut previous| previous.value.take());
    }

    pub(super) fn prepare_transition(
        &mut self,
        instance: &mut EventInstance,
        audio: &mut AudioState,
        mixer: &AudioMixer,
        beat: &mut BeatClock,
        resolve: &mut impl FnMut(&str) -> Result<Handle<acacia_audio_core::AudioClip>, AudioError>,
        controls: &super::tick::VoiceControls,
    ) -> Result<(), AudioError> {
        let Some(request) = instance
            .transition
            .as_ref()
            .filter(|request| request.start.is_none() && request.event.is_none())
        else {
            return Ok(());
        };
        if instance.spawned == 0 {
            return Ok(());
        }
        if request.at.is_none() {
            let quantization = request.quantization;
            let at = if quantization == Quantization::Immediate {
                beat.clock_sample().into()
            } else if let Some(tempo) = instance.definition.timeline.tempo {
                match super::music::local_boundary(instance, &tempo, quantization, audio, beat) {
                    Ok(Some(at)) => at,
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        Self::reject_transition(instance, &error);
                        return Ok(());
                    }
                }
            } else {
                beat.schedule_quantized(audio, quantization)?
            };
            instance.transition.as_mut().expect("pending transition").at = Some(at);
        }
        let request = instance.transition.as_ref().expect("pending transition");
        if request.overlaps() && !super::transition_cancel::cancel_predecessor(instance, audio)? {
            return Ok(());
        }
        let request = instance.transition.as_mut().expect("pending transition");
        let instrument = request.instrument.clone();
        let instrument_clip = if let Some(instrument) = &instrument {
            if request.pending_instrument.is_none() {
                request.pending_instrument = Some(resolve(&instrument.clip)?);
            }
            let handle = request
                .pending_instrument
                .as_ref()
                .expect("requested instrument");
            if matches!(handle.state(), HandleState::Missing | HandleState::Failed) {
                return Err(invalid("transition instrument clip is unavailable"));
            }
            let Some(clip) = handle.get() else {
                return Ok(());
            };
            Some(clip)
        } else {
            None
        };
        // Keep at most two prepared jumps whose renderer outcome has not yet
        // reached the output clock. Further requests coalesce until it catches
        // up, rather than retaining an unbounded chain of voice monitors.
        if request
            .previous
            .as_ref()
            .is_some_and(|previous| previous.previous.is_some())
        {
            return Ok(());
        }
        let at = request
            .at
            .as_ref()
            .expect("selected transition boundary")
            .clone();
        let (seconds, fade, late_policy, overlap) = (
            request.seconds,
            request.fade,
            request.late_policy,
            request.overlaps(),
        );
        let bridge_frames = request.bridge_frames(beat.sample_rate());
        let layered = matches!(instance.definition.instrument, Instrument::Layered { .. });
        let mut clips: Vec<_> = if layered {
            instance
                .pending_layers
                .iter()
                .map(|handle| handle.get())
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| invalid("transition layer asset is unavailable"))?
        } else if let Some(clip) = &instance.programmer_clip {
            vec![Arc::new(clip.clone())]
        } else {
            vec![
                instance
                    .pending_clip
                    .as_ref()
                    .and_then(|handle| handle.get())
                    .ok_or_else(|| invalid("transition clip asset is unavailable"))?,
            ]
        };
        let destination_count = clips.len();
        clips.extend(instrument_clip);
        let layers = match &instance.definition.instrument {
            Instrument::Layered { layers } => Some(layers.as_slice()),
            Instrument::Command { .. }
            | Instrument::Snapshot { .. }
            | Instrument::Nested { .. }
            | Instrument::Single { .. }
            | Instrument::Multi { .. }
            | Instrument::Scatterer { .. }
            | Instrument::Programmer { .. }
            | Instrument::Switch(_)
            | Instrument::Playlist(_)
            | Instrument::MusicSwitch(_)
            | Instrument::Dialogue(_) => None,
        };
        let options = super::voice_options::EventVoiceOptions {
            time_stretch: self.effective_time_stretch(instance),
            bus: mixer
                .find_bus(instance.bus())
                .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?,
            volume: controls.volume,
            playback_rate: controls.playback_rate,
            seconds,
            at,
            fade,
        };
        let layer_index = |index: usize| (layered && index < destination_count).then_some(index);
        let layer_at = |index| {
            if index == destination_count {
                instrument.as_deref().map(|layer| &layer.value)
            } else {
                layers.map(|layers| &layers[index])
            }
        };
        let prepared = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            clips.len(),
            &self.memory,
            |index| {
                let clip = &clips[index];
                let control = layer_index(index)
                    .map_or(super::layers::LayerControl::NONE, |layer| {
                        controls.layers[layer]
                    });
                let mut voice_options = options.for_layer(control).build(
                    instance,
                    clip,
                    layer_at(index),
                    glam::Vec3::ZERO,
                    !layered && index < destination_count,
                    &self.memory,
                )?;
                if index == destination_count {
                    voice_options.start_seconds = 0.0;
                    voice_options.loop_region = None;
                }
                Ok((clip.as_ref(), voice_options))
            },
        )?;
        let old = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            instance.voices.len(),
            &self.memory,
            |index| Ok(instance.voices[index].id),
        )?;
        let sample = beat.clock_sample();
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, beat.sample_rate());
        let mut voices = acacia_audio_core::memory::vector::DspVec::retaining_capacity();
        let storage = voices.prepare_growth(clips.len(), &self.memory)?;
        voices.commit_growth(storage);
        let retirement_count = instance.voices.len()
            + usize::from(instrument.is_some())
            + instance
                .transition
                .as_ref()
                .map_or(0, PendingTransition::retained_voice_count);
        let retirement = instance
            .retiring
            .prepare_growth(retirement_count, &self.memory)?;
        let (ids, progress) = audio.transition_event_group(
            &old,
            &prepared,
            instance.key_off,
            instance.paused(),
            fade,
            ducking,
            late_policy,
            overlap,
            bridge_frames,
        )?;
        instance.retiring.commit_growth(retirement);
        voices.extend_reserved(ids.into_iter().zip(prepared.iter()).enumerate().map(
            |(index, (id, (_, options)))| EventVoice {
                listeners: options.listeners,
                time_stretch: options.time_stretch,
                ducking_gain: ducking.target,
                layer_volume: layer_at(index).map_or(1.0, |layer| layer.volume),
                layer_playback_rate: layer_at(index).map_or(1.0, |layer| layer.playback_rate),
                layer: layer_index(index).map(|layer| layer as u8),
                sends: instance.sends,
                modulators: instance.modulators,
                id,
                monitor: audio.voice_monitor(id).expect("accepted transition voice"),
                volume: options.volume,
                playback_rate: options.playback_rate,
                paused: instance.paused(),
                stop_sent: false,
                key_off_sent: instance.key_off,
                dropped_markers: 0,
                placement: options.placement,
                offset: glam::Vec3::ZERO,
            },
        ));
        let instrument_voice = instrument.as_ref().and_then(|_| voices.pop());
        let previous = std::mem::replace(&mut instance.voices, voices);
        let request = instance.transition.as_mut().expect("prepared transition");
        request.instrument_voice = instrument_voice;
        request.old = previous;
        request.start = Some(Arc::clone(&progress.start));
        request.progress = Some(Arc::clone(&progress));
        instance
            .last_transition
            .as_mut()
            .expect("accepted transition")
            .progress = Some(progress);
        Ok(())
    }
}

fn invalid(message: &str) -> AudioError {
    AudioError::InvalidEvent(message.into())
}
