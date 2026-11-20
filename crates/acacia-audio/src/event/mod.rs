//! Event and snapshot data model, used on the game thread only. Loaders
//! decode the `acacia_binary` value form the importers emit; TOML never
//! enters this crate.

pub mod automation;
mod automation_runtime;
mod child_options;
mod command;
mod command_runtime;
pub(crate) mod concurrency;
mod concurrency_runtime;
mod curve;
mod dialogue;
pub(crate) mod ducking;
pub use ducking::{ConcurrencyDucking, DuckingMode};
pub mod definition;
mod effects;
pub(crate) mod forward;
mod globals;
mod inspection;
pub mod instance;
pub mod instrument;
mod layer_crossfade;
mod layers;
mod listeners;
mod modulation;
mod music;
mod music_switch;
mod nested;
pub mod notices;
pub mod parameter;
mod parameter_value;
mod parameters;
mod playlist;
mod progress;
mod reference;
mod residency;
mod routing;
pub mod runtime;
mod selection;
mod sequence;
pub mod snapshot;
mod snapshot_runtime;
mod stinger;
mod switch;
pub(crate) mod systems;
mod tempo;
mod tick;
mod time_stretch;
pub mod timeline;
mod timeline_actions;
mod transition;
mod transition_cancel;
mod transition_runtime;
pub(crate) mod transition_status;
mod transition_storage;
pub use transition_status::{TransitionPhase, TransitionStatus};
mod update;
mod virtual_behavior;
mod voice_options;
pub use instance::{AudioEventId, EventInstance, EventState};
pub use notices::AudioNotice;
pub use runtime::AudioEvents;

pub use automation::{Automation, AutomationTarget, MASTER_BUS};
pub use child_options::ChildOptions;
pub use command::EventCommand;
pub use concurrency::{
    ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyOptions,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyRule, ConcurrencyScope, ConcurrencySettings,
};
pub(crate) use concurrency::{MAX_CONCURRENCY_GROUPS, validate_group};
pub use curve::CurveShape;
pub use definition::{AudioEventDefinition, AudioEventLoader, StealingMode};
pub use dialogue::{DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent};
pub use instrument::{EventLayer, Instrument, SelectionMode};
pub use layer_crossfade::LayerCrossfade;
pub use music::TriggerStatus;
pub use music_switch::{MusicRuleMatch, MusicSwitchContainer, MusicTransitionRule};
pub use parameter::{BuiltinParameter, ParameterDefinition, ParameterFlags, ParameterKind};
pub use parameters::AudioStateGroupInspection;
pub use parameters::{AudioBusBindingInspection, AudioBusBindings};
pub use parameters::{AudioBusMeter, AudioBusMeterInspection};
pub use parameters::{
    AudioOwnerId, AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET,
};
pub use playlist::{MusicPlaylist, PlaylistItem};
pub use reference::MAX_EVENT_NESTING;
pub use sequence::{SequenceMode, SequenceSettings};
pub use snapshot::{
    ActiveSnapshot, AudioSnapshotLoader, BlendedMix, BusVolumeMix, EffectParamMix, SnapshotData,
    blend,
};
pub use stinger::{MusicSync, Stinger, StingerTable};
pub use switch::{SwitchCase, SwitchContainer};
pub use tempo::{SegmentCues, TimelineTempo};
pub use timeline::{Marker, Region, Timeline, TimelineAction};
pub use transition::{
    EventTransition, TransitionCondition, TransitionDestination, TransitionLatePolicy,
};
pub use virtual_behavior::{VirtualBehavior, VirtualSettings};

use crate::error::AudioError;

/// Prefix a nested validation error with the field that holds the value, so
/// the final message names the full path from the asset root.
pub(crate) fn nested_field(prefix: &str, result: Result<(), AudioError>) -> Result<(), AudioError> {
    result.map_err(|error| match error {
        AudioError::InvalidEvent(message) => {
            AudioError::InvalidEvent(format!("{prefix}.{message}"))
        }
        AudioError::InvalidParameter { name, reason } => {
            AudioError::InvalidEvent(format!("{prefix}.{name}: {reason}"))
        }
        other => other,
    })
}

#[cfg(test)]
#[path = "../tests/event/loader/mod.rs"]
mod loader_tests;

#[cfg(test)]
#[path = "../tests/event/schema/mod.rs"]
mod schema_tests;
