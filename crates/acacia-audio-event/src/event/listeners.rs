use super::{AudioEvents, EventInstance};
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_spatial::{spatial::listeners::AudioListenerSelection, spatial::listeners::ListenerSet};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::{ToGlam, ToScript};

impl EventInstance {
    /// Local selection copied from the definition when the event is created.
    /// None leaves selection to the parent, or the default for a root event.
    pub fn listeners(&self) -> Option<AudioListenerSelection> {
        self.listeners
    }

    pub fn effective_listeners(&self) -> AudioListenerSelection {
        self.listener_override().unwrap_or_default()
    }

    pub(super) fn listener_override(&self) -> Option<AudioListenerSelection> {
        self.inherited.listeners.or(self.listeners)
    }

    pub(super) fn spatial_position(&self) -> Option<glam::Vec3> {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            None
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        self.inherited
            .placement
            .or(self.placement)
            .and_then(|placement| match placement {
                #[cfg(feature = "dimension-3d")]
                acacia_audio_mixer::state::options::AudioPlacement::At3D(position) => Some(position),
                #[cfg(feature = "dimension-2d")]
                acacia_audio_mixer::state::options::AudioPlacement::At2D(position) => {
                    Some(position.to_glam().extend(0.0).to_script())
                }
                _ => self.position.to_script(),
            })
            .to_glam()
    }

    pub(super) fn refresh_listener_builtins(&mut self, listeners: &ListenerSet, speed: f32) {
        self.builtins = self.spatial_position().map_or([0.0; 4], |position| {
            super::automation_runtime::spatial_builtins(listeners, self.effective_listeners(), position, speed)
        });
    }
}

impl AudioEvents {
    /// Change desired listener assignment. Existing, scheduled and retiring
    /// voices retry the change during update when the command queue is full.
    pub fn set_listeners(
        &mut self,
        id: AudioEventId,
        selection: Option<AudioListenerSelection>,
    ) -> Result<(), AudioError> {
        let listeners = self.concurrency.lock().listeners;
        let instance = self.instance_mut(id)?;
        instance.listeners = selection;
        instance.refresh_listener_builtins(&listeners, instance.builtins[3]);
        self.refresh_concurrency_members();
        Ok(())
    }
}
