//! Event and snapshot data model, used on the game thread only. Loaders
//! decode the `acacia_binary` value form the importers emit; TOML never
//! enters this crate.

mod automation_runtime;
mod command_runtime;
mod concurrency_runtime;
pub(crate) mod ducking;
pub use ducking::{ConcurrencyDucking, DuckingMode};
mod effects;
pub(crate) mod forward;
mod globals;
mod inspection;
pub mod instance;
mod layers;
mod listeners;
mod modulation;
mod music;
mod nested;
pub mod notices;
pub mod parameter;
mod parameters;
mod progress;
mod reference;
mod residency;
mod routing;
pub mod runtime;
mod snapshot_runtime;
pub(crate) mod systems;
mod tick;
mod time_stretch;
mod timeline_actions;
mod transition_cancel;
mod transition_runtime;
pub(crate) mod transition_status;
mod transition_storage;
pub use transition_status::{TransitionPhase, TransitionStatus};
mod update;
mod voice_options;
pub use instance::{AudioEventId, EventInstance, EventState};
pub use notices::AudioNotice;
pub use runtime::AudioEvents;

pub use acacia_audio_device::EventCommand;
pub use acacia_audio_device::event::child_options::ChildOptions;
pub use acacia_audio_device::event::dialogue::{DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent};
pub use acacia_audio_device::event::layer_crossfade::LayerCrossfade;
pub use acacia_audio_device::event::music_switch::{
    MusicRuleMatch, MusicSwitchContainer, MusicTransitionRule,
};
pub use acacia_audio_device::event::playlist::{MusicPlaylist, PlaylistItem};
pub use acacia_audio_device::event::sequence::{SequenceMode, SequenceSettings};
pub use acacia_audio_device::event::stinger::{MusicSync, Stinger, StingerTable};
pub use acacia_audio_device::event::switch::{SwitchCase, SwitchContainer};
pub use acacia_audio_device::event::tempo::{SegmentCues, TimelineTempo};
pub use acacia_audio_device::{
    AudioEventDefinition, StealingMode, event::definition::AudioEventLoader,
};
pub use acacia_audio_device::{Automation, AutomationTarget, event::automation::MASTER_BUS};
pub use acacia_audio_device::{
    ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyOptions,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyRule, ConcurrencyScope, ConcurrencySettings,
};
pub use acacia_audio_device::{EventLayer, Instrument, SelectionMode};
pub use acacia_audio_device::{
    EventTransition, TransitionCondition, TransitionDestination, TransitionLatePolicy,
};
pub use acacia_audio_device::{Marker, Region, Timeline, TimelineAction};
pub use acacia_audio_dsp::CurveShape;
pub use acacia_audio_mixer::event::snapshot::{
    ActiveSnapshot, AudioSnapshotLoader, BlendedMix, BusVolumeMix, EffectParamMix, SnapshotData,
    blend,
};
pub use acacia_audio_mixer::event::virtual_behavior::{VirtualBehavior, VirtualSettings};
pub use music::TriggerStatus;
pub use parameter::{BuiltinParameter, ParameterDefinition, ParameterFlags, ParameterKind};
pub use parameters::AudioStateGroupInspection;
pub use parameters::{AudioBusBindingInspection, AudioBusBindings};
pub use parameters::{AudioBusMeter, AudioBusMeterInspection};
pub use parameters::{
    AudioOwnerId, AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET,
};
pub use reference::MAX_EVENT_NESTING;

#[cfg(test)]
#[path = "../tests/event/loader/mod.rs"]
pub(crate) mod loader_tests;

#[cfg(test)]
#[path = "../tests/event/schema/mod.rs"]
pub(crate) mod schema_tests;
