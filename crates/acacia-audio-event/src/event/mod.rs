//! Event and snapshot data model, used on the game thread only. Loaders
//! decode the `acacia_binary` value form the importers emit; TOML never
//! enters this crate.

mod automation_runtime;
mod command_runtime;
mod concurrency_runtime;
pub(crate) mod ducking;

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
mod parameters;
mod progress;
mod reference;
mod residency;
mod routing;
pub mod runtime;
#[cfg(feature = "native-scripts")]
pub(crate) mod script_audio;
#[cfg(feature = "native-scripts")]
pub(crate) mod script_callbacks;
#[cfg(feature = "native-scripts")]
mod script_clock;
#[cfg(feature = "native-scripts")]
mod script_instance;
#[cfg(all(feature = "native-scripts", any(feature = "dimension-2d", feature = "dimension-3d")))]
mod script_source;
#[cfg(feature = "native-scripts")]
mod script_sync;
mod snapshot_runtime;
pub(crate) mod systems;
mod tick;
mod time_stretch;
mod timeline_actions;
mod transition_cancel;
mod transition_runtime;
pub(crate) mod transition_status;
mod transition_storage;

mod update;
mod voice_options;
pub use instance::{EventInstance, EventState};

pub use runtime::{AudioEventPlayOptions, AudioEvents};
#[cfg(feature = "native-scripts")]
pub use script_audio::{AudioEventScriptExt, AudioEventStopped, AudioMarker, AudioModulationScriptExt};
#[cfg(feature = "native-scripts")]
pub use script_callbacks::AudioSubscription;
#[cfg(feature = "native-scripts")]
pub use script_clock::AudioClockScriptExt;
#[cfg(feature = "native-scripts")]
pub use script_instance::AudioEventInstance;
#[cfg(all(feature = "native-scripts", any(feature = "dimension-2d", feature = "dimension-3d")))]
pub use script_source::{AudioSourceScriptExt, AudioSpawnScriptExt};
#[cfg(feature = "native-scripts")]
pub use script_sync::AudioSyncScriptExt;

pub use music::AudioMusicTriggerStatus;

pub use parameters::AudioBusBindingInspection;
pub use parameters::AudioStateGroupInspection;

pub use parameters::{AudioOwnerId, AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET};

#[cfg(test)]
#[path = "../tests/event/loader/mod.rs"]
pub(crate) mod loader_tests;

#[cfg(test)]
#[path = "../tests/event/schema/mod.rs"]
pub(crate) mod schema_tests;
