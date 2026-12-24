//! The text size and motion the reader set for every app, as the window
//! backend reads them from the operating system.

use acacia_ecs::Resource;

/// The reader's system-wide text size and reduced-motion settings.
///
/// The window backend writes it when the app starts or resumes and when one
/// of its windows gains focus, since the reader changes these only in
/// another app. A field is `None` where the platform reports no such
/// setting, or did not answer, which leaves the project's default standing.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SystemPreferences {
    /// How many times its normal size the reader asked text to be: 1.0 is
    /// the platform's normal size.
    pub text_scale: Option<f32>,
    /// Whether the reader asked apps to keep motion to a minimum.
    pub reduced_motion: Option<bool>,
}

impl Resource for SystemPreferences {}
