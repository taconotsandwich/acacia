//! How the reader asked UI to be shown, beyond the surface it is shown on:
//! the service scripts read and override, and the system that brings the
//! reader's system-wide settings and the project's defaults into it.

use acacia_app::PlayerSettings;
use acacia_ecs::{Resource, World};
use acacia_window::SystemPreferences;

use crate::engine::{self, UIMediaPreferencesState};

/// How the reader asked UI to be shown: text larger or smaller than its
/// initial size, and less motion.
///
/// Each resolves the way a browser resolves the user's font size and
/// `prefers-reduced-motion`, from the first of these that has a value: what
/// a script set; the reader's system-wide setting, where the project's
/// player settings follow it and the platform reports one; the project's
/// default. The engine never saves what a script set: a game that offers
/// these in its options menu saves the choice with its own options and sets
/// it again when it starts.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct UIMediaPreferences {
    pub(crate) state: UIMediaPreferencesState,
}

impl UIMediaPreferences {
    /// How many times its initial size text is shown at. The root element's
    /// font size starts from it, so `rem`, `em` and percentage sizes follow
    /// it; `px` sizes, the author's absolute sizes, do not.
    #[must_use]
    pub fn text_scale(&self) -> f32 {
        self.state.text_scale.value()
    }

    /// Show text at `scale` times its initial size, over the reader's
    /// system-wide setting and the project's default, until
    /// [`reset_text_scale`](Self::reset_text_scale).
    ///
    /// # Errors
    ///
    /// Returns [`UIMediaPreferencesError::TextScaleOutOfRange`] when `scale`
    /// is not a finite number above zero.
    pub fn set_text_scale(&mut self, scale: f32) -> Result<(), UIMediaPreferencesError> {
        let scale = engine::check_set_text_scale(self, scale)?;
        engine::apply_set_text_scale(self, scale);
        Ok(())
    }

    /// Drop the text scale a script set, so the reader's system-wide setting
    /// or the project's default decides it again.
    pub fn reset_text_scale(&mut self) {
        engine::apply_reset_text_scale(self);
    }

    /// Whether motion is reduced: `prefers-reduced-motion: reduce` matches,
    /// and CSS transitions and animations finish at once.
    #[must_use]
    pub fn reduced_motion(&self) -> bool {
        self.state.reduced_motion.value()
    }

    /// Reduce motion, or not, over the reader's system-wide setting and the
    /// project's default, until
    /// [`reset_reduced_motion`](Self::reset_reduced_motion).
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        engine::apply_set_reduced_motion(self, reduced);
    }

    /// Drop the reduced motion a script set, so the reader's system-wide
    /// setting or the project's default decides it again.
    pub fn reset_reduced_motion(&mut self) {
        engine::apply_reset_reduced_motion(self);
    }
}

impl Resource for UIMediaPreferences {}

/// Why a media preference was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UIMediaPreferencesError {
    /// The text scale is not a finite number above zero.
    #[error("UI text scale must be finite and > 0")]
    TextScaleOutOfRange,
}

/// Bring the reader's system-wide settings, as the window backend read them,
/// and the project's defaults, from its player settings, into
/// [`UIMediaPreferences`], so scripts and the style pass read what they
/// resolve to. What a script set stays as it is. A system text scale that is
/// no finite number above zero counts as unreported, and a project default
/// that is none counts as the initial size.
pub fn ui_media_preferences_system(world: &mut World) {
    let system = world
        .get_resource::<SystemPreferences>()
        .map_or_else(SystemPreferences::default, |system| *system);
    let project = world.get_resource::<PlayerSettings>().map(|player| {
        (
            player.default_text_scale,
            player.follow_system_text_scale,
            player.default_reduced_motion,
            player.follow_system_reduced_motion,
        )
    });
    let Some(mut preferences) = world.get_resource_mut::<UIMediaPreferences>() else {
        return;
    };
    let mut state = preferences.state;
    state.text_scale.system = system.text_scale.and_then(positive_finite);
    state.reduced_motion.system = system.reduced_motion;
    if let Some((text_scale, follow_text_scale, reduced_motion, follow_reduced_motion)) = project {
        state.text_scale.default = positive_finite(text_scale).unwrap_or(1.0);
        state.text_scale.follow_system = follow_text_scale;
        state.reduced_motion.default = reduced_motion;
        state.reduced_motion.follow_system = follow_reduced_motion;
    }
    if state != preferences.state {
        preferences.state = state;
    }
}

/// `scale` when it is a finite number above zero.
pub(crate) fn positive_finite(scale: f32) -> Option<f32> {
    (scale.is_finite() && scale > 0.0).then_some(scale)
}

#[cfg(test)]
#[path = "tests/media_preferences.rs"]
mod tests;
