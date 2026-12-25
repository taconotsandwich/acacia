//! The color vision filter a game's frame is drawn through: which color
//! vision deficiency it simulates or corrects for, and how strongly. It is a
//! player preference for the whole output, every camera and the UI, so it
//! is one choice for the world rather than a setting of each renderer. The
//! render pipeline settings author the filter a game starts with, and
//! [`ColorVision`] lays the player's choice over it at runtime.

use acacia_ecs::Resource;

/// A color vision deficiency: the kind of cone a person sees without.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColorVisionDeficiency {
    /// The long-wavelength (red) cones; reds and greens look alike and reds
    /// look dark.
    #[default]
    Protanopia,
    /// The medium-wavelength (green) cones; reds and greens look alike.
    Deuteranopia,
    /// The short-wavelength (blue) cones; blues and greens, and yellows and
    /// pinks, look alike.
    Tritanopia,
}

impl ColorVisionDeficiency {
    /// Every deficiency, in the order a settings file and the C ABI count
    /// them.
    pub const ALL: [Self; 3] = [Self::Protanopia, Self::Deuteranopia, Self::Tritanopia];

    /// The name a settings schema shows the deficiency under.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Protanopia => "Protanopia",
            Self::Deuteranopia => "Deuteranopia",
            Self::Tritanopia => "Tritanopia",
        }
    }
}

/// What the color vision filter does to the frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColorVisionMode {
    /// The frame is drawn as it is.
    #[default]
    Off,
    /// The frame is drawn as a person with the deficiency sees it, so a game
    /// can test its colors.
    Simulate,
    /// The frame's colors are shifted so that a person with the deficiency
    /// can tell apart the colors they would confuse.
    Correct,
}

impl ColorVisionMode {
    /// Every mode, in the order a settings file and the C ABI count them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Simulate, Self::Correct];

    /// The name a settings schema shows the mode under.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Simulate => "Simulate",
            Self::Correct => "Correct",
        }
    }
}

/// A color vision filter: the deficiency it simulates or corrects for, what
/// it does to the frame, and how strong the deficiency is, from `0`, normal
/// color vision, to `1`, a complete lack of the cone. The default leaves the
/// frame as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorVisionFilter {
    pub deficiency: ColorVisionDeficiency,
    pub mode: ColorVisionMode,
    pub strength: f32,
}

impl Default for ColorVisionFilter {
    fn default() -> Self {
        Self {
            deficiency: ColorVisionDeficiency::default(),
            mode: ColorVisionMode::default(),
            strength: 1.0,
        }
    }
}

/// A color vision option a [`ColorVision`] setter refuses.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ColorVisionError {
    #[error("color vision strength must be from 0 to 1, found {strength}")]
    InvalidStrength { strength: f32 },
}

/// The color vision filter a game sets at runtime, such as from its options
/// menu, over the one the render pipeline settings author. An option left
/// `None` is the settings'; one that is set replaces it from the next frame
/// drawn. Applying the settings again changes only what `None` falls back
/// to. The engine saves none of it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ColorVision {
    deficiency: Option<ColorVisionDeficiency>,
    mode: Option<ColorVisionMode>,
    strength: Option<f32>,
}

impl Resource for ColorVision {}

impl ColorVision {
    /// The deficiency the filter simulates or corrects for, or `None` for the
    /// render pipeline settings'.
    pub fn deficiency(&self) -> Option<ColorVisionDeficiency> {
        self.deficiency
    }

    /// Simulate or correct for `deficiency`, or for the render pipeline
    /// settings' deficiency for `None`.
    pub fn set_deficiency(&mut self, deficiency: Option<ColorVisionDeficiency>) {
        apply_set_color_vision_deficiency(self, deficiency);
    }

    /// What the filter does to the frame, or `None` for the render pipeline
    /// settings' mode.
    pub fn mode(&self) -> Option<ColorVisionMode> {
        self.mode
    }

    /// Draw the frame through the filter in `mode`, or in the render pipeline
    /// settings' mode for `None`.
    pub fn set_mode(&mut self, mode: Option<ColorVisionMode>) {
        apply_set_color_vision_mode(self, mode);
    }

    /// How strong the deficiency is, from `0` to `1`, or `None` for the
    /// render pipeline settings' strength.
    pub fn strength(&self) -> Option<f32> {
        self.strength
    }

    /// Filter for a deficiency of `strength`, from `0`, normal color vision,
    /// to `1`, a complete lack of the cone, or of the render pipeline
    /// settings' strength for `None`. Refuses a strength that is not finite
    /// or outside `0` to `1`.
    pub fn set_strength(&mut self, strength: Option<f32>) -> Result<(), ColorVisionError> {
        let strength = check_set_color_vision_strength(self, strength)?;
        apply_set_color_vision_strength(self, strength);
        Ok(())
    }

    /// The filter the frame is drawn through: these options over `authored`.
    pub(crate) fn over(&self, authored: ColorVisionFilter) -> ColorVisionFilter {
        ColorVisionFilter {
            deficiency: self.deficiency.unwrap_or(authored.deficiency),
            mode: self.mode.unwrap_or(authored.mode),
            strength: self.strength.unwrap_or(authored.strength),
        }
    }
}

/// The strength [`ColorVision::set_strength`] sets for `strength`.
pub fn check_set_color_vision_strength(
    _current: &ColorVision,
    strength: Option<f32>,
) -> Result<Option<f32>, ColorVisionError> {
    match strength {
        Some(strength) if !(0.0..=1.0).contains(&strength) => Err(ColorVisionError::InvalidStrength { strength }),
        strength => Ok(strength),
    }
}

pub fn apply_set_color_vision_deficiency(target: &mut ColorVision, deficiency: Option<ColorVisionDeficiency>) {
    target.deficiency = deficiency;
}

pub fn apply_set_color_vision_mode(target: &mut ColorVision, mode: Option<ColorVisionMode>) {
    target.mode = mode;
}

pub fn apply_set_color_vision_strength(target: &mut ColorVision, strength: Option<f32>) {
    target.strength = strength;
}

#[cfg(test)]
#[path = "tests/color_vision/mod.rs"]
mod tests;
