//! `Animator3D` wrappers delegating owned parameter overrides to
//! [`acacia_animation_core::engine`].

use acacia_core::playback::PlaybackOwner;
use acacia_value::Value;

use super::Animator3D;

impl Animator3D {
    /// Write a parameter on behalf of `owner` until [`Self::release_owner`]. A
    /// later write by the same owner replaces its value. False for no owner, an
    /// unknown parameter or kind, a non-finite value, or when the animator is
    /// already at [`acacia_animation_core::MAX_PARAMETER_OVERRIDES`].
    pub(crate) fn set_owned_parameter(&mut self, owner: PlaybackOwner, name: &str, value: Value) -> bool {
        acacia_animation_core::engine::set_owned_parameter(
            &mut self.parameter_overrides,
            &mut self.parameters,
            &self.parameter_layout,
            owner,
            name,
            value,
        )
    }

    pub(super) fn release_owned_parameters(&mut self, owner: PlaybackOwner) {
        acacia_animation_core::engine::release_owned_parameters(
            &mut self.parameter_overrides,
            &mut self.parameters,
            &self.parameter_layout,
            owner,
        );
    }
}

#[cfg(test)]
#[path = "../tests/components/parameter_overrides.rs"]
mod tests;
