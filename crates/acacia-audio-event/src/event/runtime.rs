use super::{instance::EventInstance, instance::EventState};
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::BeatTracker;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_device::AudioConcurrencyPlayback;
use acacia_audio_device::event::notices::Notices;
use acacia_audio_device::notices::{AudioEventStoppedNotice, AudioMarkerNotice, AudioProgrammerRequest, PendingNotice};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_event_model::instrument::InstrumentInternal as _;
use acacia_audio_event_model::parameter_value::invalid;
use acacia_audio_event_model::selection::{Random, Selections};
use acacia_audio_event_model::{AudioEventDefinition, Instrument};
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::state::options::AudioPlacement;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AudioEventPlayOptions {
    pub listeners: Option<acacia_audio_spatial::AudioListenerSelection>,
    pub volume: Option<f32>,
    pub playback_rate: Option<f32>,
    pub time_stretch: Option<acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions>,
    pub concurrency_owner: Option<acacia_audio_core::AudioOwnerId>,
    pub quantize: Quantization,
    pub placement: Option<AudioPlacement>,
}

impl AudioEventPlayOptions {
    /// Replaces [`Self::listeners`].
    pub fn with_listeners(mut self, listeners: acacia_audio_spatial::AudioListenerSelection) -> Self {
        self.listeners = Some(listeners);
        self
    }

    /// Replaces [`Self::volume`].
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = Some(volume);
        self
    }

    /// Replaces [`Self::playback_rate`].
    pub fn with_playback_rate(mut self, playback_rate: f32) -> Self {
        self.playback_rate = Some(playback_rate);
        self
    }

    /// Replaces [`Self::time_stretch`].
    pub fn with_time_stretch(
        mut self,
        time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
    ) -> Self {
        self.time_stretch = Some(time_stretch);
        self
    }

    /// Replaces [`Self::concurrency_owner`].
    pub fn with_concurrency_owner(mut self, concurrency_owner: acacia_audio_core::AudioOwnerId) -> Self {
        self.concurrency_owner = Some(concurrency_owner);
        self
    }

    /// Replaces [`Self::quantize`].
    pub fn with_quantize(mut self, quantize: Quantization) -> Self {
        self.quantize = quantize;
        self
    }

    /// Replaces [`Self::placement`].
    pub fn with_placement(mut self, placement: AudioPlacement) -> Self {
        self.placement = Some(placement);
        self
    }
}

impl Default for AudioEventPlayOptions {
    fn default() -> Self {
        Self {
            listeners: None,
            volume: None,
            playback_rate: None,
            time_stretch: None,
            concurrency_owner: None,
            quantize: Quantization::Immediate,
            placement: None,
        }
    }
}

pub struct AudioEvents {
    pub(super) processors: acacia_audio_device::processor::AudioProcessors,
    pub(super) memory: acacia_audio_core::AudioMemory,
    pub(super) banks: acacia_audio_device::AudioBanks,
    pub(super) concurrency: acacia_audio_device::event::concurrency::SharedConcurrency,
    pub(super) instances: acacia_audio_core::memory::table::Table<AudioEventId, EventInstance>,
    pub(super) retired_definitions: acacia_audio_core::memory::table::Table<AudioEventId, Arc<AudioEventDefinition>>,
    pub(super) globals: super::globals::GlobalTable,
    pub(super) syncs: super::parameters::GameSyncs,
    pub(super) selections: Selections,
    pub(super) random: Random,
    pub(super) notices: Notices,
    pub(super) pending_markers: acacia_audio_core::memory::buffer::DspBuffer<AudioEventId>,
    pub(super) beat_tracker: BeatTracker,
    pub(super) last_sample: Option<u64>,
    pub(super) next_id: u32,
    pub(super) updating: usize,
    /// Which `AudioEvents` this is, so a script handle made by another one
    /// is told apart although both count their events from one.
    #[cfg(feature = "native-scripts")]
    pub(super) script_scope: u32,
    /// The callbacks scripts registered for the notices of these events.
    #[cfg(feature = "native-scripts")]
    pub(super) script_callbacks: super::script_callbacks::ScriptCallbacks,
    capacity: usize,
}

impl acacia_ecs::Resource for AudioEvents {}

impl AudioEvents {
    /// Create an event controller bound to this engine. Update it with the same `AudioState`.
    pub fn new(audio: &acacia_audio_device::AudioState, capacity: usize, seed: u64) -> Result<Self, AudioError> {
        acacia_audio_mixer::config::register_event_apply(crate::plugin::apply_event_settings);
        let notices = Notices::new(&audio.memory())?;
        let pending_markers = acacia_audio_core::memory::buffer::DspBuffer::filled(
            2 * acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES,
            AudioEventId::from_raw(0),
            &audio.memory(),
        )?;
        Ok(Self {
            processors: audio.processors()?.clone(),
            memory: audio.memory(),
            banks: audio.banks().clone(),
            concurrency: audio.concurrency_internal().clone(),
            instances: acacia_audio_core::memory::table::Table::retaining_capacity(),
            retired_definitions: acacia_audio_core::memory::table::Table::retaining_capacity(),
            globals: Default::default(),
            syncs: Default::default(),
            selections: Default::default(),
            random: Random::new(seed),
            notices,
            pending_markers,
            beat_tracker: BeatTracker::new(),
            last_sample: None,
            next_id: 1,
            updating: 0,
            #[cfg(feature = "native-scripts")]
            script_scope: super::script_instance::next_scope(),
            #[cfg(feature = "native-scripts")]
            script_callbacks: Default::default(),
            capacity,
        })
    }

    pub fn create(&mut self, definition: Arc<AudioEventDefinition>) -> Result<AudioEventId, AudioError> {
        definition.validate()?;
        if self.instances.len() + self.updating >= self.capacity {
            return Err(invalid("event capacity exhausted"));
        }
        for parameter in &definition.parameters {
            if parameter
                .flags
                .intersects(AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::OWNER)
                && let Some(global) = self.globals.get(&parameter.name)
                && global.definition != *parameter
            {
                return Err(invalid("conflicting global parameter definitions"));
            }
        }
        let storage = self.instances.prepare_growth(self.updating + 1, &self.memory)?;
        let retirement = self
            .retired_definitions
            .prepare_growth(self.instances.len() + self.updating + 1, &self.memory)?;
        let effects = super::effects::prepare(&definition, &self.processors, &self.memory)?;
        let instance = EventInstance::new(Arc::clone(&definition), effects, &self.memory)?;
        let globals = super::globals::PreparedGlobals::new(&self.globals, &definition, &self.memory)?;
        let id = self.concurrency.lock().event_id()?;
        self.next_id = id.raw() + 1;
        globals.install(&mut self.globals);
        self.retired_definitions.commit_growth(retirement);
        self.instances.commit_growth(storage);
        self.instances.insert_reserved(id, instance);
        Ok(id)
    }

    /// Definitions of released events kept until their pending markers are read.
    pub fn retired_definition_count(&self) -> usize {
        self.retired_definitions.len()
    }

    pub fn instance(&self, id: AudioEventId) -> Option<&EventInstance> {
        self.instances.get(&id)
    }
    pub fn state(&self, id: AudioEventId) -> EventState {
        self.instance(id).map_or(EventState::Stopped, EventInstance::state)
    }
    pub(super) fn instance_mut(&mut self, id: AudioEventId) -> Result<&mut EventInstance, AudioError> {
        self.instances
            .get_mut(&id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))
    }

    pub fn play_event(
        &mut self,
        definition: Arc<AudioEventDefinition>,
        options: &AudioEventPlayOptions,
    ) -> Result<AudioEventId, AudioError> {
        let id = self.create(definition)?;
        let apply = (|| {
            if let Some(listeners) = options.listeners {
                self.set_listeners(id, Some(listeners))?;
            }
            if let Some(volume) = options.volume {
                self.set_volume(id, volume)?;
            }
            if let Some(playback_rate) = options.playback_rate {
                self.set_playback_rate(id, playback_rate)?;
            }
            self.set_concurrency_owner(id, options.concurrency_owner)?;
            if let Some(time_stretch) = options.time_stretch {
                self.set_time_stretch(id, time_stretch)?;
            }
            if let Some(placement) = options.placement {
                self.set_placement(id, placement)?;
            }
            self.start(id, options.quantize)
        })();
        if let Err(error) = apply {
            let _ = self.release(id);
            return Err(error);
        }
        Ok(id)
    }

    pub fn start(&mut self, id: AudioEventId, quantization: Quantization) -> Result<(), AudioError> {
        self.start_with_residency(id, quantization, &[])
    }

    pub(super) fn start_with_residency(
        &mut self,
        id: AudioEventId,
        quantization: Quantization,
        inherited: &[Arc<acacia_audio_device::AudioBankLease>],
    ) -> Result<(), AudioError> {
        if matches!(
            quantization,
            Quantization::NextBeatMultiple(0) | Quantization::NextNoteDivision(0)
        ) {
            return Err(invalid("quantization requires a nonzero musical grid"));
        }
        let instance = self.instance_mut(id)?;
        if instance.is_runtime_owned() {
            return Err(invalid("a runtime-owned event cannot be restarted"));
        }
        if !matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Err(invalid("event already started"));
        }
        let definition = Arc::clone(&instance.definition);
        let leases = super::residency::retain(&self.banks, &definition, inherited)?;
        self.admit_event(id)?;
        let instance = self.instance_mut(id)?;
        instance.bank_leases = leases;
        instance.state = EventState::Playing;
        instance.last_transition = None;
        instance.requested_start = Some(quantization);
        instance.start_at = None;
        instance.last_sample = None;
        instance.timeline = instance.seek.unwrap_or(0.0);
        instance.played_seconds = 0.0;
        instance.initial_markers_sent = false;
        instance.timeline_actions.clear();
        instance.pending_clip = None;
        instance.pending_layers.clear();
        instance.nested.pending = None;
        instance.spawned = 0;
        instance.next_spawn = 0.0;
        instance.key_off = false;
        instance.paused = false;
        instance.programmer_requested = false;
        instance.error = None;
        instance.ducking = Default::default();
        let (sample, rate) = {
            let concurrency = self.concurrency.lock();
            (concurrency.clock.current_samples(), concurrency.clock.sample_rate())
        };
        self.refresh_ducking(sample, rate);
        Ok(())
    }

    pub fn stop(&mut self, id: AudioEventId, fade: AudioFade) -> Result<(), AudioError> {
        if !fade.seconds.is_finite() || fade.seconds < 0.0 {
            return Err(invalid("invalid stop fade"));
        }
        let instance = self.instance_mut(id)?;
        if instance.state != EventState::Stopped {
            instance.state = EventState::Stopping;
            instance.stop_fade = fade;
            instance.reset_parameters();
        }
        let mut concurrency = self.concurrency.lock();
        concurrency.members.remove(&AudioConcurrencyPlayback::Event(id));
        concurrency.forced_stops.remove(&AudioConcurrencyPlayback::Event(id));
        Ok(())
    }
    pub fn stop_all(&mut self, fade: AudioFade) -> Result<(), AudioError> {
        fade.validate()?;
        for instance in self.instances.values_mut() {
            if instance.state != EventState::Stopped {
                instance.state = EventState::Stopping;
                instance.stop_fade = fade;
                instance.reset_parameters();
            }
        }
        let mut concurrency = self.concurrency.lock();
        for id in self.instances.keys() {
            concurrency.members.remove(&AudioConcurrencyPlayback::Event(*id));
            concurrency.forced_stops.remove(&AudioConcurrencyPlayback::Event(*id));
        }
        Ok(())
    }
    pub fn key_off(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        instance.key_off_modulators();
        if let Some(child) = instance.nested.children.current
            && self.instances.get(&child).is_some_and(|instance| !instance.released)
        {
            self.key_off(child)?;
        }
        Ok(())
    }
    pub fn pause(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        self.instance_mut(id)?.paused = true;
        Ok(())
    }
    pub fn resume(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        self.instance_mut(id)?.paused = false;
        Ok(())
    }
    pub fn release(&mut self, id: AudioEventId) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        if instance.is_runtime_owned() {
            return Err(invalid("a runtime-owned event cannot be released"));
        }
        instance.released = true;
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            self.instances.remove(&id);
        }
        Ok(())
    }
    pub fn set_volume(&mut self, id: AudioEventId, volume: f32) -> Result<(), AudioError> {
        if !volume.is_finite() || volume < 0.0 {
            return Err(invalid("volume must be finite and non-negative"));
        }
        self.instance_mut(id)?.volume = volume;
        self.refresh_concurrency_members();
        Ok(())
    }
    pub fn set_playback_rate(&mut self, id: AudioEventId, playback_rate: f32) -> Result<(), AudioError> {
        if !playback_rate.is_finite() || playback_rate <= 0.0 {
            return Err(invalid("playback_rate must be finite and positive"));
        }
        self.instance_mut(id)?.playback_rate = playback_rate.clamp(1.0 / 16.0, 4.0);
        Ok(())
    }
    pub fn set_placement(&mut self, id: AudioEventId, placement: AudioPlacement) -> Result<(), AudioError> {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let valid = match placement {
            #[cfg(feature = "dimension-3d")]
            AudioPlacement::At3D(position) => position.is_finite(),
            #[cfg(feature = "dimension-2d")]
            AudioPlacement::At2D(position) => position.is_finite(),
            #[cfg(feature = "dimension-3d")]
            AudioPlacement::Attached3D(_) => true,
            #[cfg(feature = "dimension-2d")]
            AudioPlacement::Attached2D(_) => true,
        };
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        if !valid {
            return Err(invalid("event position must be finite"));
        }
        self.instance_mut(id)?.placement = Some(placement);
        self.refresh_concurrency_members();
        Ok(())
    }
    pub fn set_programmer_clip(&mut self, id: AudioEventId, clip: &AudioClip) -> Result<(), AudioError> {
        let instance = self.instance_mut(id)?;
        if !matches!(instance.definition.instrument, Instrument::Programmer { .. }) {
            return Err(invalid("event has no programmer instrument"));
        }
        if instance.spawned != 0 {
            return Err(invalid("programmer instrument already playing"));
        }
        instance.programmer_clip = Some(clip.clone());
        Ok(())
    }
    /// Move the timeline cursor to `seconds`. A playing event seeks its
    /// voices on the next update and its markers fire again from there; an
    /// event that has not started begins at that position. A position past
    /// the end of the clip ends the event.
    pub fn set_timeline_position(&mut self, id: AudioEventId, seconds: f64) -> Result<(), AudioError> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(invalid("timeline position must be finite and non-negative"));
        }
        let instance = self.instance_mut(id)?;
        if !instance.definition.instrument.has_seekable_timeline() {
            return Err(invalid(
                "scatterer, snapshot and command events have no seekable timeline",
            ));
        }
        let child = instance.nested.children.current;
        if let Some(child) = child {
            self.set_timeline_position(child, seconds)?;
        }
        let memory = self.memory.clone();
        let instance = self.instance_mut(id)?;
        if child.is_none()
            && instance.spawned != 0
            && matches!(instance.state, EventState::Playing | EventState::Sustaining)
        {
            Self::request_transition(
                instance,
                super::transition_runtime::PendingTransition::new(
                    seconds,
                    Quantization::Immediate,
                    AudioFade::linear(0.002),
                    acacia_audio_mixer::event::AudioTransitionLatePolicy::WaitForReady,
                    true,
                    None,
                    None,
                ),
                &memory,
            )?;
            instance.seek = None;
        } else {
            instance.seek = child.is_none().then_some(seconds);
            instance.timeline = seconds;
        }
        instance.timeline_actions.clear();
        Ok(())
    }
    pub fn timeline_position(&self, id: AudioEventId) -> f64 {
        self.instance(id).map_or(0.0, EventInstance::timeline_position)
    }
    pub fn drain_notices(&mut self) -> impl Iterator<Item = PendingNotice> + '_ {
        let shared: Vec<_> = self.concurrency.lock().decisions.drain().collect();
        self.notices.drain().chain(shared)
    }

    /// Encodes one [`PendingNotice`] produced or observed with this controller
    /// into the unified [`acacia_events::EngineEventQueue`].
    pub fn publish_notice_to_engine_queue(
        &self,
        queue: &mut acacia_events::EngineEventQueue,
        notice: &PendingNotice,
        sample_rate: u32,
    ) -> bool {
        let marker_info = match notice {
            PendingNotice::Marker(AudioMarkerNotice { event, index, .. }) => self
                .marker(*event, *index)
                .map(|def| (def.name.as_str(), def.position_seconds)),
            _ => None,
        };
        let event_released = match notice {
            PendingNotice::ProgrammerRequest(AudioProgrammerRequest { event, .. })
            | PendingNotice::EventStopped(AudioEventStoppedNotice { event }) => {
                self.instance(*event).is_none_or(|instance| instance.is_released())
            }
            _ => false,
        };
        acacia_audio_device::notices::publish_notice_to_engine_queue(
            queue,
            notice,
            sample_rate,
            marker_info,
            event_released,
        )
    }
    pub fn dropped_notices(&self) -> u64 {
        self.notices
            .dropped()
            .saturating_add(self.concurrency.lock().decisions.dropped())
    }
    /// Original clock notices omitted by bounded catch-up, before fan-out to
    /// Rust and managed queues. Queue overflow is included in dropped_notices.
    pub fn dropped_clock_notices(&self) -> u64 {
        self.beat_tracker.dropped_notices()
    }

    pub(crate) fn record_dropped_notices(&mut self, count: u64) {
        self.notices.record_dropped(count);
    }
}

#[cfg(test)]
#[path = "../tests/event/runtime.rs"]
pub(crate) mod tests;
