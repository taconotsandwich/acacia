//! Engine-facing plumbing of the audio event script API: what the host and
//! this crate's own systems need of it, and no script names.

use crate::{AudioEventInstance, AudioEventStopped, AudioMarker};

/// Seal supertrait keeping extension traits in this crate implemented only for
/// the engine types they extend.
pub trait Sealed {}

impl Sealed for acacia_audio_device::Audio {}
impl Sealed for acacia_audio_voice::voice::modulation::AudioModulation {}

/// A marker an event instance crossed, as the audio update hands it to
/// [`AudioEventInstance::on_marker`]. The host exposes this event to scripts
/// so the handle reads it; a script names only the [`AudioMarker`] inside.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMarkerCrossed {
    pub(crate) event: AudioEventInstance,
    pub(crate) marker: AudioMarker,
}

impl acacia_ecs::Event for AudioMarkerCrossed {}

/// Registers the events the audio update sends for scripts in `world`.
pub fn register_script_events(world: &mut acacia_ecs::World) {
    world.register_event::<AudioMarkerCrossed>();
    world.register_event::<AudioEventStopped>();
}
