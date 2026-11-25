use acacia_audio_clock::Fade;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::definition::AudioEventDefinitionInternal as _;
use std::sync::Arc;

use acacia_audio_clock::Quantization;
use acacia_audio_core::{AudioClip, AudioError, VoiceId};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::parameter_value::ParameterValue;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::{event::parameter::ParameterDefinition, event::parameter::ParameterFlags};
use acacia_audio_voice::voice::monitor::VoiceMonitor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum EventState {
    Created,
    Playing,
    Sustaining,
    Stopping,
    Stopped,
}

pub(super) struct EventVoice {
    pub listeners: acacia_audio_spatial::spatial::listeners::ListenerSelection,
    pub time_stretch: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
    pub ducking_gain: f32,
    pub layer_volume: f32,
    pub layer_playback_rate: f32,
    /// Index into the layers of a layered instrument, when this voice plays one.
    pub layer: Option<u8>,
    pub sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
        acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub modulators: [Option<acacia_audio_voice::voice::modulation::control::ModulatorSlot>;
        acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub id: VoiceId,
    pub monitor: VoiceMonitor,
    pub volume: f32,
    pub playback_rate: f32,
    pub paused: bool,
    pub stop_sent: bool,
    pub key_off_sent: bool,
    pub dropped_markers: u64,
    pub placement: Option<Placement>,
    pub offset: glam::Vec3,
}

pub struct EventInstance {
    pub(super) bank_leases:
        acacia_audio_core::memory::buffer::DspBuffer<Arc<acacia_audio_device::AudioBankLease>>,
    pub(super) listeners: Option<acacia_audio_spatial::spatial::listeners::ListenerSelection>,
    pub(super) timeline_actions: super::timeline_actions::TimelineActions,
    pub(super) time_stretch: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
    pub(super) ducking: acacia_audio_mixer::event::ducking::DuckingState,
    pub(super) concurrency_owner: u64,
    pub(super) transition: Option<super::transition_runtime::PendingTransition>,
    pub(super) last_transition:
        Option<acacia_audio_mixer::event::transition_status::TransitionObservation>,
    pub(super) transition_matches: acacia_audio_core::memory::buffer::DspBuffer<bool>,
    pub(super) layer_start: Option<Arc<acacia_audio_voice::voice::group::GroupStart>>,
    pub(super) auto_release: bool,
    pub(super) snapshot: super::snapshot_runtime::SnapshotState,
    pub(super) nested: super::nested::NestedState,
    pub(super) music: super::music::MusicState,
    pub(super) inherited: super::nested::InheritedControls,
    pub(super) effects: acacia_audio_core::memory::buffer::DspBuffer<super::effects::EventEffect>,
    pub(super) sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
        acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub(super) modulators: [Option<acacia_audio_voice::voice::modulation::control::ModulatorSlot>;
        acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub(super) definition: Arc<AudioEventDefinition>,
    pub(super) state: EventState,
    pub(super) parameters: acacia_audio_core::memory::buffer::DspBuffer<ParameterValue>,
    pub(super) builtins: [f32; 4],
    pub(super) voices: acacia_audio_core::memory::vector::DspVec<EventVoice>,
    pub(super) retiring: acacia_audio_core::memory::vector::DspVec<EventVoice>,
    pub(super) volume: f32,
    pub(super) playback_rate: f32,
    pub(super) placement: Option<Placement>,
    pub(super) paused: bool,
    pub(super) released: bool,
    pub(super) key_off: bool,
    pub(super) requested_start: Option<Quantization>,
    pub(super) start_at: Option<acacia_audio_clock::ScheduledTime>,
    pub(super) last_sample: Option<u64>,
    pub(super) timeline: f64,
    /// A timeline position the game asked for, applied to the voices on the
    /// next update or used as the start offset of the first voice.
    pub(super) seek: Option<f64>,
    pub(super) played_seconds: f64,
    pub(super) initial_markers_sent: bool,
    pub(super) spawned: u32,
    pub(super) next_spawn: f64,
    pub(super) stop_fade: Fade,
    pub(super) programmer_clip: Option<AudioClip>,
    pub(super) programmer_requested: bool,
    pub(super) error: Option<String>,
    pub(super) previous_position: Option<glam::Vec3>,
    pub(super) position: Option<glam::Vec3>,
    pub(super) pending_layers:
        acacia_audio_core::memory::vector::DspVec<acacia_loader::Handle<AudioClip>>,
    pub(super) pending_clip: Option<acacia_loader::Handle<AudioClip>>,
    pub(super) pending_offset: glam::Vec3,
}

impl EventInstance {
    /// Fade of the next voice: a crossfade the parent asked for, else `fade_in`.
    pub(super) fn entry_fade(&self) -> Fade {
        self.nested.entry_fade.unwrap_or(self.definition.fade_in)
    }

    pub(super) fn scheduled_start(
        &self,
        audio: &acacia_audio_device::AudioState,
        beat: &mut acacia_audio_clock::BeatClock,
    ) -> Result<acacia_audio_clock::ScheduledTime, AudioError> {
        if let Some(at) = &self.start_at {
            return Ok(at.clone());
        }
        match self.requested_start.unwrap_or(Quantization::Immediate) {
            Quantization::Immediate => Ok(beat.clock_sample().into()),
            grid => beat.schedule_quantized(audio, grid),
        }
    }

    pub(super) fn new(
        definition: Arc<AudioEventDefinition>,
        effects: acacia_audio_core::memory::buffer::DspBuffer<super::effects::EventEffect>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        let transition_matches = acacia_audio_core::memory::buffer::DspBuffer::filled(
            definition.timeline.transitions.len(),
            false,
            memory,
        )?;
        let parameters = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            definition.parameters.len(),
            memory,
            |index| Ok(ParameterValue::new(&definition.parameters[index])),
        )?;
        Ok(Self {
            bank_leases: Default::default(),
            listeners: definition.listeners,
            timeline_actions: Default::default(),
            time_stretch: definition.time_stretch,
            ducking: Default::default(),
            concurrency_owner: 0,
            transition: None,
            last_transition: None,
            transition_matches,
            layer_start: None,
            auto_release: false,
            music: Default::default(),
            nested: {
                let (inherit_bus, inherit_parameters) =
                    super::nested::storage::child_inheritance(&definition.instrument);
                super::nested::NestedState {
                    inherit_bus,
                    inherit_parameters,
                    ..Default::default()
                }
            },
            snapshot: Default::default(),
            inherited: Default::default(),
            effects,
            sends: definition.initial_sends().expect("validated event sends"),
            modulators: std::array::from_fn(|slot| {
                definition
                    .modulators
                    .get(slot)
                    .copied()
                    .map(acacia_audio_voice::voice::modulation::control::ModulatorSlot::new)
            }),
            parameters,
            definition,
            state: EventState::Created,
            builtins: [0.0; 4],
            voices: acacia_audio_core::memory::vector::DspVec::retaining_capacity(),
            retiring: acacia_audio_core::memory::vector::DspVec::retaining_capacity(),
            volume: 1.0,
            playback_rate: 1.0,
            placement: None,
            paused: false,
            released: false,
            key_off: false,
            requested_start: None,
            start_at: None,
            last_sample: None,
            timeline: 0.0,
            seek: None,
            played_seconds: 0.0,
            initial_markers_sent: false,
            spawned: 0,
            next_spawn: 0.0,
            stop_fade: Fade::NONE,
            programmer_clip: None,
            programmer_requested: false,
            error: None,
            previous_position: None,
            position: None,
            pending_layers: Default::default(),
            pending_clip: None,
            pending_offset: glam::Vec3::ZERO,
        })
    }

    /// Parent ownership does not transfer through this ID.
    pub fn parent(&self) -> Option<AudioEventId> {
        self.nested.parent
    }

    /// Runtime-owned events may be controlled but cannot be restarted or
    /// released by a caller. They are retained until their playback finishes.
    pub fn is_runtime_owned(&self) -> bool {
        self.auto_release || self.nested.parent.is_some()
    }

    /// Asset reference used by a nested or command instrument; empty for a root.
    pub fn asset_reference(&self) -> &str {
        &self.nested.reference
    }

    pub fn definition(&self) -> &AudioEventDefinition {
        &self.definition
    }

    /// Effective bus for playback and bus automation. A nested parent may
    /// override the asset's bus when creating this instance.
    pub fn bus(&self) -> &str {
        self.nested
            .inherited_bus
            .as_deref()
            .unwrap_or(&self.definition.bus)
    }
    pub fn state(&self) -> EventState {
        self.state
    }
    pub fn concurrency_owner(&self) -> u64 {
        self.concurrency_owner
    }
    pub fn is_released(&self) -> bool {
        self.released
    }
    pub fn volume(&self) -> f32 {
        self.volume
    }
    pub fn playback_rate(&self) -> f32 {
        self.playback_rate
    }
    pub fn paused(&self) -> bool {
        self.paused || self.inherited.paused
    }
    pub fn timeline_position(&self) -> f64 {
        self.seek
            .or_else(|| {
                self.transition
                    .as_ref()
                    .filter(|request| request.immediate_cursor)
                    .map(|request| request.seconds)
            })
            .unwrap_or(self.timeline)
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(super) fn reset_parameters(&mut self) {
        for (definition, value) in self.definition.parameters.iter().zip(&mut self.parameters) {
            if !definition
                .flags
                .intersects(ParameterFlags::GLOBAL | ParameterFlags::HOLD_ON_STOP)
            {
                *value = ParameterValue::new(definition);
            }
        }
    }

    pub(super) fn parameter_definition(&self, name: &str) -> Option<(usize, &ParameterDefinition)> {
        self.definition
            .parameters
            .iter()
            .enumerate()
            .find(|(_, p)| p.name == name)
    }

    pub(super) fn local_parameter(&self, index: usize) -> f32 {
        self.nested
            .inherited_parameters
            .get(index)
            .copied()
            .flatten()
            .unwrap_or_else(|| self.parameters[index].read(&self.definition.parameters[index].kind))
    }
}
