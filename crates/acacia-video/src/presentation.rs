//! How a surface's picture is placed inside the box the layout gave it.
//!
//! Held on the surface for the reason the audio settings are: a source change
//! replaces the session, and a game that asked for letterboxing is talking
//! about the surface rather than about the clip that happens to be on it. It is
//! also why these answer for a surface with no session at all, which is the one
//! a game configures before handing it a source.
//!
//! Nothing here reads the layout. The presenter turns these plus the box the
//! layout produced into the transform the shader samples with, once per frame,
//! and that is the only place the two meet.

/// How the picture is scaled into the box.
///
/// The names are `object-fit`'s, because the element this presents is the one
/// `object-fit` was written for and a second vocabulary for one idea helps
/// nobody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoFit {
    /// Scale until the whole picture fits, leaving bars on the axis that runs
    /// out first. The default, because it is the only fit that never lies about
    /// the picture's shape.
    #[default]
    Contain,
    /// Scale until the box is filled, cropping the axis that overflows.
    Cover,
    /// Fill the box on both axes, distorting the picture to do it.
    Stretch,
    /// One video pixel per layout pixel, cropped or bordered as the box
    /// requires. What a pixel-art clip wants, and the only fit that does not
    /// resample.
    Native,
}

impl VideoFit {
    /// The value this fit crosses the ABI as. Declared once here and asserted
    /// against the generated constants, so the two spellings cannot drift.
    pub fn code(self) -> u8 {
        match self {
            Self::Contain => 0,
            Self::Cover => 1,
            Self::Stretch => 2,
            Self::Native => 3,
        }
    }

    /// The fit a code names, or `None` when it names none -- which is what a
    /// caller sending a value from a newer build looks like, and is refused
    /// rather than rounded to a fit nobody asked for.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Contain),
            1 => Some(Self::Cover),
            2 => Some(Self::Stretch),
            3 => Some(Self::Native),
            _ => None,
        }
    }

    /// The fit an authored `object-fit` attribute names, or `None` when it
    /// names none.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "contain" => Some(Self::Contain),
            "cover" => Some(Self::Cover),
            "stretch" | "fill" => Some(Self::Stretch),
            "native" | "none" => Some(Self::Native),
            _ => None,
        }
    }
}

/// Where the picture sits in the box, and how it is scaled to get there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoPresentation {
    fit: VideoFit,
    align: [f32; 2],
    fit_override: bool,
    align_override: bool,
    /// Whether a stop returns the surface to its poster rather than leaving a
    /// picture on it. Off, so a stop looks the way it always has.
    poster_when_stopped: bool,
}

impl Default for VideoPresentation {
    fn default() -> Self {
        Self {
            fit: VideoFit::default(),
            align: [0.5, 0.5],
            fit_override: false,
            align_override: false,
            poster_when_stopped: false,
        }
    }
}

impl VideoPresentation {
    /// How the picture is scaled into the box.
    pub fn fit(self) -> VideoFit {
        self.fit
    }

    pub fn set_fit(&mut self, fit: VideoFit) {
        self.fit = fit;
        self.fit_override = true;
    }

    /// Where the picture sits along each axis, from zero at the left and top
    /// edge to one at the right and bottom. Centred by default.
    ///
    /// It is the anchor for whichever axis has slack, so it moves the bars
    /// under [`VideoFit::Contain`] and chooses what survives the crop under
    /// [`VideoFit::Cover`]. Under [`VideoFit::Stretch`] there is no slack and
    /// it does nothing.
    pub fn alignment(self) -> [f32; 2] {
        self.align
    }

    pub fn set_alignment(&mut self, x: f32, y: f32) {
        self.align = [clamp_unit(x), clamp_unit(y)];
        self.align_override = true;
    }

    /// Whether stopping returns the surface to its poster.
    ///
    /// Off by default, which is a stopped surface still showing a picture. Note
    /// what that picture is: a stop rewinds, so the decoder lands back on the
    /// first frame and it is the start of the clip that stays on screen rather
    /// than the frame playback happened to end on. Turning this on is what a
    /// player wanting its poster back at the end of a clip asks for -- an
    /// unlooped clip reaching its end stops, so it takes this path too.
    ///
    /// Pausing is unaffected either way. Holding the current frame is what a
    /// pause is.
    pub fn poster_when_stopped(self) -> bool {
        self.poster_when_stopped
    }

    pub fn set_poster_when_stopped(&mut self, poster_when_stopped: bool) {
        self.poster_when_stopped = poster_when_stopped;
    }

    /// The 3x2 column-major affine taking a quad coordinate to a coordinate in
    /// the *displayed* picture, which is what
    /// [`crate::DisplayGeometry::sample_transform`] then takes to a coded one.
    ///
    /// `picture` is therefore the display size rather than the coded size --
    /// [`crate::DisplayGeometry::display_size`] -- because a quarter turn
    /// exchanges the axes and a non-square pixel stretches one of them, and a
    /// letterbox computed against the coded shape would be the wrong shape.
    ///
    /// One transform covers all four fits because all four are the same
    /// question -- what fraction of the box does the picture occupy, and where
    /// in the slack does it sit. A fit that overflows gives a picture
    /// coordinate inside the unit square for every quad coordinate, which is a
    /// crop; one that underflows gives coordinates outside it, which the shader
    /// draws as nothing. That is where the bars come from: they are not
    /// geometry, they are the absence of picture.
    ///
    /// It is also why this cannot be handed to `ExternalTextureDescriptor`
    /// unchanged, whose `sample_transform` is documented to keep the unit
    /// square inside the texture. Contain and native routinely leave it, on
    /// purpose. Adopting an external texture later means giving it the
    /// geometry alone and keeping the fit where it is.
    ///
    /// A box or a picture with no area has no fit to compute, so it takes the
    /// identity and the surface is drawn stretched -- which is what a zero-sized
    /// quad shows either way.
    pub fn fit_transform(self, picture: [f32; 2], box_size: [f32; 2]) -> [f32; 6] {
        use crate::decode::IDENTITY_TRANSFORM as IDENTITY;
        if !picture.iter().chain(box_size.iter()).all(|v| *v > 0.0) {
            return IDENTITY;
        }

        // The fraction of the box each axis of the picture occupies.
        let occupancy = match self.fit {
            VideoFit::Stretch => [1.0, 1.0],
            VideoFit::Native => [picture[0] / box_size[0], picture[1] / box_size[1]],
            VideoFit::Contain | VideoFit::Cover => {
                let by_width = box_size[0] / picture[0];
                let by_height = box_size[1] / picture[1];
                let scale = if self.fit == VideoFit::Contain {
                    by_width.min(by_height)
                } else {
                    by_width.max(by_height)
                };
                [
                    picture[0] * scale / box_size[0],
                    picture[1] * scale / box_size[1],
                ]
            }
        };

        if !occupancy.iter().all(|v| v.is_finite() && *v > 0.0) {
            return IDENTITY;
        }
        let origin = [
            self.align[0] * (1.0 - occupancy[0]),
            self.align[1] * (1.0 - occupancy[1]),
        ];
        [
            1.0 / occupancy[0],
            0.0,
            0.0,
            1.0 / occupancy[1],
            -origin[0] / occupancy[0],
            -origin[1] / occupancy[1],
        ]
    }

    #[cfg(feature = "ui")]
    pub(crate) fn clear_fit(&mut self) {
        self.fit = VideoFit::default();
        self.fit_override = false;
    }

    #[cfg(feature = "ui")]
    pub(crate) fn clear_alignment(&mut self) {
        self.align = [0.5, 0.5];
        self.align_override = false;
    }

    /// Mounted video follows CSS for fields that the media API or authored
    /// media attributes have not overridden. Both paths use paint's fit math.
    #[cfg(feature = "ui")]
    pub(crate) fn image_layout(
        self,
        mut style: acacia_ui_paint::UiObjectImageLayout,
    ) -> acacia_ui_paint::UiObjectImageLayout {
        let configured = self.configured_layout();
        if self.fit_override {
            style.fit = configured.fit;
        }
        if self.align_override {
            style.position = configured.position;
        }
        style
    }

    #[cfg(feature = "ui")]
    fn configured_layout(self) -> acacia_ui_paint::UiObjectImageLayout {
        use acacia_ui_paint::{
            UiBackgroundPositionAxis, UiImageLength, UiObjectFit, UiObjectImageLayout,
        };
        UiObjectImageLayout {
            fit: match self.fit {
                VideoFit::Contain => UiObjectFit::Contain,
                VideoFit::Cover => UiObjectFit::Cover,
                VideoFit::Stretch => UiObjectFit::Fill,
                VideoFit::Native => UiObjectFit::None,
            },
            position: self.align.map(|value| {
                UiBackgroundPositionAxis::Offset(UiImageLength::Percent(value * 100.0))
            }),
        }
    }
}

/// The alignment an authored `object-position` names.
///
/// A subset of the property: one or two components, each a keyword, a
/// percentage, or a fraction, with the first naming the horizontal axis. One
/// component sets both, which is what `object-position: center` means. A
/// percentage is a percentage of the slack rather than of the box, which is
/// also what the property means -- and is what falls out of anchoring the
/// picture rather than positioning it.
///
/// Anything else is refused rather than guessed at, so a value nobody wrote
/// never reaches the shader: the surface keeps the default and the markup is
/// visibly ignored.
pub fn parse_alignment(value: &str) -> Option<[f32; 2]> {
    let mut parts = value.split_whitespace();
    let x = align_component(parts.next()?)?;
    let y = match parts.next() {
        Some(part) => align_component(part)?,
        None => x,
    };
    if parts.next().is_some() {
        return None;
    }
    Some([clamp_unit(x), clamp_unit(y)])
}

fn align_component(part: &str) -> Option<f32> {
    match part {
        "left" | "top" => Some(0.0),
        "center" => Some(0.5),
        "right" | "bottom" => Some(1.0),
        _ => match part.strip_suffix('%') {
            Some(number) => number.parse::<f32>().ok().map(|percent| percent / 100.0),
            None => part.parse::<f32>().ok(),
        },
    }
    .filter(|value| value.is_finite())
}

fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
