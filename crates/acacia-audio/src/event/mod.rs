//! Event and snapshot data model, used on the game thread only. Loaders
//! decode the `acacia_binary` value form the importers emit; TOML never
//! enters this crate.

pub mod automation;
mod automation_runtime;
mod command;
mod command_runtime;
pub(crate) mod concurrency;
mod concurrency_runtime;
pub(crate) mod ducking;
pub use ducking::{ConcurrencyDucking, DuckingMode};
pub mod definition;
mod effects;
pub(crate) mod forward;
mod globals;
mod inspection;
pub mod instance;
pub mod instrument;
mod layers;
mod listeners;
mod modulation;
mod nested;
pub mod notices;
pub mod parameter;
mod parameter_value;
mod parameters;
mod progress;
mod reference;
mod residency;
mod routing;
pub mod runtime;
mod selection;
pub mod snapshot;
mod snapshot_runtime;
pub(crate) mod systems;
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
mod voice_options;
pub use instance::{AudioEventId, EventInstance, EventState};
pub use notices::AudioNotice;
pub use runtime::AudioEvents;

pub use automation::{Automation, AutomationTarget};
pub use command::EventCommand;
pub use concurrency::{
    ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyOptions,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyRule, ConcurrencyScope, ConcurrencySettings,
};
pub use definition::{AudioEventDefinition, AudioEventLoader, StealingMode};
pub use instrument::{EventLayer, Instrument, SelectionMode};
pub use parameter::{BuiltinParameter, ParameterDefinition, ParameterFlags, ParameterKind};
pub use snapshot::{
    ActiveSnapshot, AudioSnapshotLoader, BlendedMix, BusVolumeMix, EffectParamMix, SnapshotData,
    blend,
};
pub use timeline::{Marker, Region, Timeline, TimelineAction};
pub use transition::{
    EventTransition, TransitionCondition, TransitionDestination, TransitionLatePolicy,
};

use crate::error::AudioError;

/// Prefix a nested validation error with the field that holds the value, so
/// the final message names the full path from the asset root.
fn nested_field(prefix: &str, result: Result<(), AudioError>) -> Result<(), AudioError> {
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
