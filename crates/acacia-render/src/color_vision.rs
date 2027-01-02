//! The color vision filter a game's frame is drawn through: which color
//! vision deficiency it simulates or corrects for, and how strongly. It is a
//! player preference for the whole output, every camera and the UI, so it
//! is one choice for the world rather than a setting of each renderer. The
//! render pipeline settings author the filter a game starts with, and
//! [`ColorVision`] lays the player's choice over it at runtime. The output
//! stage draws each finished frame through it.
//!
//! The whole filter is one 3x3 matrix in linear RGB:
//!
//! - Simulation uses the matrices of Machado, Oliveira and Fernandes, "A
//!   Physiologically-based Model for Simulation of Color Vision Deficiency"
//!   (IEEE TVCG 15(6), 2009). They are fitted to measured cone responses,
//!   map linear RGB to linear RGB, keep grays gray, and come for severities
//!   from 0 to 1 in steps of 0.1, so a strength between two of them blends
//!   the pair.
//! - Correction is the daltonization of Fidaner, Lin and Ozguven, "Analysis
//!   of Color Blindness" (Stanford, 2005): the error between the image and
//!   its simulation is the information the person loses, and a fixed
//!   matrix adds it back into the channels they still see. Their matrix
//!   moves the red-green error into green and blue; for tritanopia the
//!   same matrix is mirrored to move the lost blue error into red and
//!   green. Both stay linear in the image, so the corrected image is the
//!   image times `I + E (I - S)`.

use acacia_ecs::Resource;

/// A color vision deficiency: the kind of cone a person sees without.
#[repr(u8)]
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
    pub const ALL: &'static [Self] = &[Self::Protanopia, Self::Deuteranopia, Self::Tritanopia];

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
#[repr(u8)]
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
    pub const ALL: &'static [Self] = &[Self::Off, Self::Simulate, Self::Correct];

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

impl ColorVisionFilter {
    /// The matrix the filter draws linear RGB through, or `None` when it
    /// leaves the frame as it is.
    pub(crate) fn matrix(&self) -> Option<Matrix> {
        if self.strength <= 0.0 {
            return None;
        }
        let (table, shift) = model(self.deficiency);
        let simulation = simulation_matrix(table, self.strength);
        match self.mode {
            ColorVisionMode::Simulate => Some(simulation),
            ColorVisionMode::Correct => Some(correction_matrix(&simulation, shift)),
            ColorVisionMode::Off => None,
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

/// A 3x3 matrix over linear RGB, by row.
pub(crate) type Matrix = [[f32; 3]; 3];

/// The matrix that leaves linear RGB as it is.
pub(crate) const IDENTITY: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Machado et al. (2009), protanomaly at severity 0.0, 0.1, ... 1.0.
const PROTANOPIA: [Matrix; 11] = [
    IDENTITY,
    [
        [0.856167, 0.182038, -0.038205],
        [0.029342, 0.955115, 0.015544],
        [-0.002880, -0.001563, 1.004443],
    ],
    [
        [0.734766, 0.334872, -0.069637],
        [0.051840, 0.919198, 0.028963],
        [-0.004928, -0.004209, 1.009137],
    ],
    [
        [0.630323, 0.465641, -0.095964],
        [0.069181, 0.890046, 0.040773],
        [-0.006308, -0.007724, 1.014032],
    ],
    [
        [0.539009, 0.579343, -0.118352],
        [0.082546, 0.866121, 0.051332],
        [-0.007136, -0.011959, 1.019095],
    ],
    [
        [0.458064, 0.679578, -0.137642],
        [0.092785, 0.846313, 0.060902],
        [-0.007494, -0.016807, 1.024301],
    ],
    [
        [0.385450, 0.769005, -0.154455],
        [0.100526, 0.829802, 0.069673],
        [-0.007442, -0.022190, 1.029632],
    ],
    [
        [0.319627, 0.849633, -0.169261],
        [0.106241, 0.815969, 0.077790],
        [-0.007025, -0.028051, 1.035076],
    ],
    [
        [0.259411, 0.923008, -0.182420],
        [0.110296, 0.804340, 0.085364],
        [-0.006276, -0.034346, 1.040622],
    ],
    [
        [0.203876, 0.990338, -0.194214],
        [0.112975, 0.794542, 0.092483],
        [-0.005222, -0.041043, 1.046265],
    ],
    [
        [0.152286, 1.052583, -0.204868],
        [0.114503, 0.786281, 0.099216],
        [-0.003882, -0.048116, 1.051998],
    ],
];

/// Machado et al. (2009), deuteranomaly at severity 0.0, 0.1, ... 1.0.
const DEUTERANOPIA: [Matrix; 11] = [
    IDENTITY,
    [
        [0.866435, 0.177704, -0.044139],
        [0.049567, 0.939063, 0.011370],
        [-0.003453, 0.007233, 0.996220],
    ],
    [
        [0.760729, 0.319078, -0.079807],
        [0.090568, 0.889315, 0.020117],
        [-0.006027, 0.013325, 0.992702],
    ],
    [
        [0.675425, 0.433850, -0.109275],
        [0.125303, 0.847755, 0.026942],
        [-0.007950, 0.018572, 0.989378],
    ],
    [
        [0.605511, 0.528560, -0.134071],
        [0.155318, 0.812366, 0.032316],
        [-0.009376, 0.023176, 0.986200],
    ],
    [
        [0.547494, 0.607765, -0.155259],
        [0.181692, 0.781742, 0.036566],
        [-0.010410, 0.027275, 0.983136],
    ],
    [
        [0.498864, 0.674741, -0.173604],
        [0.205199, 0.754872, 0.039929],
        [-0.011131, 0.030969, 0.980162],
    ],
    [
        [0.457771, 0.731899, -0.189670],
        [0.226409, 0.731012, 0.042579],
        [-0.011595, 0.034333, 0.977261],
    ],
    [
        [0.422823, 0.781057, -0.203881],
        [0.245752, 0.709602, 0.044646],
        [-0.011843, 0.037423, 0.974421],
    ],
    [
        [0.392952, 0.823610, -0.216562],
        [0.263559, 0.690210, 0.046232],
        [-0.011910, 0.040281, 0.971630],
    ],
    [
        [0.367322, 0.860646, -0.227968],
        [0.280085, 0.672501, 0.047413],
        [-0.011820, 0.042940, 0.968881],
    ],
];

/// Machado et al. (2009), tritanomaly at severity 0.0, 0.1, ... 1.0.
const TRITANOPIA: [Matrix; 11] = [
    IDENTITY,
    [
        [0.926670, 0.092514, -0.019184],
        [0.021191, 0.964503, 0.014306],
        [0.008437, 0.054813, 0.936750],
    ],
    [
        [0.895720, 0.133330, -0.029050],
        [0.029997, 0.945400, 0.024603],
        [0.013027, 0.104707, 0.882266],
    ],
    [
        [0.905871, 0.127791, -0.033662],
        [0.026856, 0.941251, 0.031893],
        [0.013410, 0.148296, 0.838294],
    ],
    [
        [0.948035, 0.089490, -0.037526],
        [0.014364, 0.946792, 0.038844],
        [0.010853, 0.193991, 0.795156],
    ],
    [
        [1.017277, 0.027029, -0.044306],
        [-0.006113, 0.958479, 0.047634],
        [0.006379, 0.248708, 0.744913],
    ],
    [
        [1.104996, -0.046633, -0.058363],
        [-0.032137, 0.971635, 0.060503],
        [0.001336, 0.317922, 0.680742],
    ],
    [
        [1.193214, -0.109812, -0.083402],
        [-0.058496, 0.979410, 0.079086],
        [-0.002346, 0.403492, 0.598854],
    ],
    [
        [1.257728, -0.139648, -0.118081],
        [-0.078003, 0.975409, 0.102594],
        [-0.003316, 0.501214, 0.502102],
    ],
    [
        [1.278864, -0.125333, -0.153531],
        [-0.084748, 0.957674, 0.127074],
        [-0.000989, 0.601151, 0.399838],
    ],
    [
        [1.255528, -0.076749, -0.178779],
        [-0.078411, 0.930809, 0.147602],
        [0.004733, 0.691367, 0.303900],
    ],
];

/// Fidaner et al. (2005): the red-green error goes into green and blue.
const RED_GREEN_ERROR_SHIFT: Matrix = [[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]];

/// The same shift mirrored: the blue error goes into red and green.
const BLUE_ERROR_SHIFT: Matrix = [[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0, 0.0, 0.0]];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut product = [[0.0; 3]; 3];
    for (row, out) in product.iter_mut().enumerate() {
        for (column, value) in out.iter_mut().enumerate() {
            *value = (0..3).map(|k| a[row][k] * b[k][column]).sum();
        }
    }
    product
}

/// The simulation table and the error shift of `deficiency`.
fn model(deficiency: ColorVisionDeficiency) -> (&'static [Matrix; 11], &'static Matrix) {
    match deficiency {
        ColorVisionDeficiency::Protanopia => (&PROTANOPIA, &RED_GREEN_ERROR_SHIFT),
        ColorVisionDeficiency::Deuteranopia => (&DEUTERANOPIA, &RED_GREEN_ERROR_SHIFT),
        ColorVisionDeficiency::Tritanopia => (&TRITANOPIA, &BLUE_ERROR_SHIFT),
    }
}

/// How a person with a deficiency of `strength` sees linear RGB, from that
/// deficiency's `table`.
fn simulation_matrix(table: &[Matrix; 11], strength: f32) -> Matrix {
    let steps = (table.len() - 1) as f32;
    let position = strength.clamp(0.0, 1.0) * steps;
    let lower = (position.floor() as usize).min(table.len() - 2);
    let blend = position - lower as f32;
    let mut matrix = [[0.0; 3]; 3];
    for (row, out) in matrix.iter_mut().enumerate() {
        for (column, value) in out.iter_mut().enumerate() {
            let from = table[lower][row][column];
            let to = table[lower + 1][row][column];
            *value = from + (to - from) * blend;
        }
    }
    matrix
}

/// The matrix that shifts linear RGB so a person whose deficiency
/// `simulation` models tells apart the colors they would confuse, adding
/// the lost error back through `shift`.
fn correction_matrix(simulation: &Matrix, shift: &Matrix) -> Matrix {
    let mut lost = [[0.0; 3]; 3];
    for (row, out) in lost.iter_mut().enumerate() {
        for (column, value) in out.iter_mut().enumerate() {
            *value = IDENTITY[row][column] - simulation[row][column];
        }
    }
    let restored = multiply(shift, &lost);
    let mut matrix = IDENTITY;
    for (row, out) in matrix.iter_mut().enumerate() {
        for (column, value) in out.iter_mut().enumerate() {
            *value += restored[row][column];
        }
    }
    matrix
}

#[cfg(test)]
#[path = "tests/color_vision/mod.rs"]
mod tests;
