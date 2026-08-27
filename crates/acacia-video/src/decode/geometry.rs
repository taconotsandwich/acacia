//! What a container says about the shape of a picture, as opposed to its
//! colour: rotation, mirroring, the crop that trims coded padding away, and
//! the pixel aspect ratio that says coded pixels are not square.
//!
//! All four are one affine on sample coordinates, which is
//! `wgpu::ExternalTextureDescriptor::sample_transform`'s shape and is carried
//! here for the same reason [`crate::FrameColor`] carries the colour fields in
//! that descriptor's shape: whatever presents the frame -- this crate's shader
//! today, an `ExternalTexture` later, a hardware backend's own surface after
//! that -- reads one description rather than four special cases.
//!
//! Composing them in the sampler is also what keeps them free. A rotation done
//! as geometry needs a second quad; done here it is four numbers in a uniform,
//! and the picture is resampled exactly once whatever the media asked for.

/// A quarter-turn, clockwise as the picture is displayed.
///
/// Only quarter turns, because that is what container metadata expresses and
/// what a sampler can do without resampling twice. A display matrix naming any
/// other angle is refused by the decoder that read it rather than rounded to
/// the nearest turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    None,
    Cw90,
    Cw180,
    Cw270,
}

impl Rotation {
    /// Whether this turn exchanges the picture's width and height.
    pub fn swaps_axes(self) -> bool {
        matches!(self, Self::Cw90 | Self::Cw270)
    }

    /// The nearest quarter turn to `degrees` clockwise, or `None` when the
    /// angle is not a quarter turn.
    ///
    /// The tolerance is a hundredth of a degree, which is far wider than the
    /// 16.16 fixed point a display matrix stores and far narrower than any
    /// angle a container means to express. Rounding a genuine 30-degree
    /// rotation to zero would present a picture nobody authored.
    pub fn from_degrees_clockwise(degrees: f64) -> Option<Self> {
        let normalized = degrees.rem_euclid(360.0);
        let quarter = normalized / 90.0;
        let nearest = quarter.round();
        if (quarter - nearest).abs() > 0.000_1 {
            return None;
        }
        match nearest as i64 % 4 {
            0 => Some(Self::None),
            1 => Some(Self::Cw90),
            2 => Some(Self::Cw180),
            _ => Some(Self::Cw270),
        }
    }
}

/// The visible rectangle inside the coded picture, in coded pixels.
///
/// A codec codes in whole blocks, so a 1080-line picture is coded as 1088 and
/// the container says which rows to show. MP4 spells this `clap`, Matroska
/// spells it as four `PixelCrop` elements, and both mean this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CropRect {
    /// The whole coded picture, which is what a container that says nothing
    /// means.
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: f32::INFINITY,
        height: f32::INFINITY,
    };

    /// This rectangle intersected with a coded picture of `size`, as a
    /// normalized `[x, y, width, height]` in coded coordinates.
    ///
    /// Clamped rather than trusted. A crop reaching outside the coded picture
    /// would sample a plane past its own edge, which is a stretched row of
    /// whatever the sampler clamps to rather than a visible error.
    fn normalized(self, size: [f32; 2]) -> [f32; 4] {
        if !size.iter().all(|value| *value > 0.0) {
            return [0.0, 0.0, 1.0, 1.0];
        }
        let x = self.x.clamp(0.0, size[0]);
        let y = self.y.clamp(0.0, size[1]);
        let width = self.width.clamp(0.0, size[0] - x);
        let height = self.height.clamp(0.0, size[1] - y);
        if width <= 0.0 || height <= 0.0 {
            return [0.0, 0.0, 1.0, 1.0];
        }
        [x / size[0], y / size[1], width / size[0], height / size[1]]
    }
}

impl Default for CropRect {
    fn default() -> Self {
        Self::FULL
    }
}

/// How coded pixels become a displayed picture.
///
/// Identity by default, which is what a source that signals nothing means and
/// what the canonical profile produces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayGeometry {
    /// Applied after the mirror, so the pair reads in the order a display
    /// matrix composes them.
    pub rotation: Rotation,
    /// Horizontal mirror, applied to the coded picture before the rotation.
    pub mirrored: bool,
    /// The visible rectangle inside the coded picture.
    pub crop: CropRect,
    /// Displayed width of one coded pixel divided by its height. One is
    /// square, which is every canonical-profile clip.
    ///
    /// Applied to the cropped picture and before the rotation, because it
    /// describes the pixels rather than the frame they are arranged in.
    pub pixel_aspect_ratio: f32,
}

impl Default for DisplayGeometry {
    fn default() -> Self {
        Self {
            rotation: Rotation::None,
            mirrored: false,
            crop: CropRect::FULL,
            pixel_aspect_ratio: 1.0,
        }
    }
}

impl DisplayGeometry {
    /// Whether this leaves the coded picture exactly as it is, so a presenter
    /// can skip the composition and a test can say the two paths agree.
    pub fn is_identity(&self) -> bool {
        self.rotation == Rotation::None
            && !self.mirrored
            && self.crop == CropRect::FULL
            && self.pixel_aspect_ratio == 1.0
    }

    /// The size the picture is meant to be seen at, given the coded size.
    ///
    /// This rather than the coded size is what a fit has to be computed
    /// against: a quarter turn exchanges the axes, and a non-square pixel
    /// stretches one of them, so a box that letterboxes the coded shape
    /// correctly would letterbox the displayed shape wrongly.
    pub fn display_size(&self, coded: [f32; 2]) -> [f32; 2] {
        if !coded.iter().all(|value| *value > 0.0) {
            return coded;
        }
        let [_, _, width, height] = self.crop.normalized(coded);
        let mut size = [
            coded[0] * width * self.pixel_aspect_ratio.max(f32::MIN_POSITIVE),
            coded[1] * height,
        ];
        if self.rotation.swaps_axes() {
            size.swap(0, 1);
        }
        size
    }

    /// The 3x2 column-major affine taking a normalized coordinate in the
    /// *displayed* picture to the normalized coordinate to sample from the
    /// coded planes: `coded = [m0 m2 m4; m1 m3 m5] * (x, y, 1)`.
    ///
    /// `coded` is the coded size, because the crop is stated in coded pixels
    /// and there is nothing else to measure it against. It is the same size
    /// [`Self::display_size`] is asked about, and a caller passing one of them
    /// two different answers gets a picture placed against one and sampled
    /// from the other.
    ///
    /// The pixel aspect ratio is absent on purpose. It changes the shape the
    /// picture is drawn at, never which texel a point of it comes from, so it
    /// belongs to [`Self::display_size`] and applying it here as well would
    /// scale the picture twice.
    pub fn sample_transform(&self, coded: [f32; 2]) -> [f32; 6] {
        let [x, y, width, height] = self.crop.normalized(coded);
        // Unit square to unit square, in displayed orientation. Each arm names
        // where the displayed origin lands and which way the two axes run, so
        // a quarter turn is a choice of corner rather than a matrix to derive.
        let (origin, along_x, along_y) = match self.rotation {
            Rotation::None => ([0.0, 0.0], [1.0, 0.0], [0.0, 1.0]),
            Rotation::Cw90 => ([0.0, 1.0], [0.0, -1.0], [1.0, 0.0]),
            Rotation::Cw180 => ([1.0, 1.0], [-1.0, 0.0], [0.0, -1.0]),
            Rotation::Cw270 => ([1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]),
        };
        let mirror = if self.mirrored { -1.0 } else { 1.0 };
        // The mirror is applied in coded space, so it flips the coded x axis:
        // every column's x component negates and the origin moves to the far
        // edge. Doing it after the rotation instead would mirror the displayed
        // picture's x axis, which for a quarter turn is the other axis.
        let coded_x = |value: f32| if self.mirrored { 1.0 - value } else { value };
        let scale = [width, height];
        let column = |vector: [f32; 2]| [vector[0] * mirror * scale[0], vector[1] * scale[1]];
        let [ax, ay] = column(along_x);
        let [bx, by] = column(along_y);
        [
            ax,
            ay,
            bx,
            by,
            x + coded_x(origin[0]) * width,
            y + origin[1] * height,
        ]
    }
}

/// `left * right`, both 3x2 column-major affines, applied right to left.
///
/// The two exist separately because they answer to different owners: the fit
/// is authored on the surface and changes when the box does, and the geometry
/// is the media's and changes when the clip does. One uniform holds the
/// product, so the shader stays a single multiply whichever of them moved.
pub fn compose(left: [f32; 6], right: [f32; 6]) -> [f32; 6] {
    let apply = |x: f32, y: f32, translate: bool| {
        [
            left[0] * x + left[2] * y + if translate { left[4] } else { 0.0 },
            left[1] * x + left[3] * y + if translate { left[5] } else { 0.0 },
        ]
    };
    let [ax, ay] = apply(right[0], right[1], false);
    let [bx, by] = apply(right[2], right[3], false);
    let [cx, cy] = apply(right[4], right[5], true);
    [ax, ay, bx, by, cx, cy]
}

/// The affine that changes nothing.
pub const IDENTITY_TRANSFORM: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

#[cfg(test)]
#[path = "../tests/decode/geometry/mod.rs"]
mod tests;
