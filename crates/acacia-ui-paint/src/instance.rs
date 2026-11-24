/// A single axis-aligned UI rectangle.
///
/// The shader renders this two ways from one instance:
/// - **fill** when `border_widths` are all zero: a rounded-rect fill clipped to
///   `corner_radii` (`[top_left, top_right, bottom_right, bottom_left]`);
/// - **border ring** when any `border_width` is non-zero: the annulus between
///   the outer rounded rect (`corner_radii`) and an inner rounded rect inset by
///   `border_widths` (`[top, right, bottom, left]`), leaving the interior
///   untouched so a transparent-background element keeps its transparent centre.
///
/// A plain square fill is simply all-zero `corner_radii` and `border_widths`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiRectInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    /// Outer corner radii: `[top_left, top_right, bottom_right, bottom_left]`.
    pub corner_radii: [f32; 4],
    /// Per-side border widths `[top, right, bottom, left]`. All zero => solid
    /// fill; any non-zero => border ring.
    pub border_widths: [f32; 4],
}

impl UiRectInstance {
    /// A square, un-rounded solid fill.
    pub fn solid(position: [f32; 2], size: [f32; 2], color: [f32; 4]) -> Self {
        Self {
            position,
            size,
            color,
            corner_radii: [0.0; 4],
            border_widths: [0.0; 4],
        }
    }

    /// A rounded solid fill with per-corner radii
    /// (`[top_left, top_right, bottom_right, bottom_left]`).
    pub fn fill(
        position: [f32; 2],
        size: [f32; 2],
        color: [f32; 4],
        corner_radii: [f32; 4],
    ) -> Self {
        Self {
            position,
            size,
            color,
            corner_radii,
            border_widths: [0.0; 4],
        }
    }

    /// A border ring: the stroke between the outer rounded rect and an inner
    /// rect inset by `border_widths` (`[top, right, bottom, left]`), with the
    /// interior left transparent.
    pub fn border_ring(
        position: [f32; 2],
        size: [f32; 2],
        color: [f32; 4],
        corner_radii: [f32; 4],
        border_widths: [f32; 4],
    ) -> Self {
        Self {
            position,
            size,
            color,
            corner_radii,
            border_widths,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiTextInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiImageLength {
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiBackgroundSizeValue {
    Auto,
    Length(UiImageLength),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiBackgroundSize {
    Explicit {
        width: UiBackgroundSizeValue,
        height: UiBackgroundSizeValue,
    },
    Cover,
    Contain,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiBackgroundPositionAxis {
    Offset(UiImageLength),
    Start(UiImageLength),
    End(UiImageLength),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiBackgroundRepeatStyle {
    Repeat,
    NoRepeat,
    Space,
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiBackgroundImageLayout {
    pub size: UiBackgroundSize,
    pub position: [UiBackgroundPositionAxis; 2],
    pub repeat: [UiBackgroundRepeatStyle; 2],
}

/// How a replaced element's own image is sized inside its box.
///
/// `Fill` is what every image in this engine drew before fitting existed, so a
/// document that says nothing about fitting keeps the geometry it had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiObjectFit {
    #[default]
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}

/// The layout of a replaced element's image: how it is sized, and where the
/// sized image sits in whatever space is left over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiObjectImageLayout {
    pub fit: UiObjectFit,
    pub position: [UiBackgroundPositionAxis; 2],
}

/// Which vocabulary decides an image instance's geometry.
///
/// The three are exhaustive and none of them is a default: replaced content
/// (an `<img>`, or the surface a package attached to an element) is fitted by
/// `object-fit`; a CSS background image is fitted by `background-size` and may
/// repeat; a nine-slice instance was given its quad and its UVs by the code
/// that built it and is fitted by nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiImagePlacement {
    Object(UiObjectImageLayout),
    Background(UiBackgroundImageLayout),
    Authored,
}

/// How an image batch filters the texels it samples.
///
/// This is a policy over one upload, never a second copy of it: the same
/// texture and the same view answer both variants, and only the sampler bound
/// beside them differs. So an asset drawn smoothly on one element and pixelated
/// on another is uploaded once, and a dynamic source keeps whatever
/// upload and storage lifecycle it already had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiImageSampler {
    /// Linear filtering, which is what every image did before the policy
    /// existed.
    #[default]
    Smooth,
    /// Nearest-texel filtering, so an enlarged image shows square pixels.
    Pixelated,
}

impl UiImageSampler {
    /// The two policies in the order the per-source bind groups are stored in.
    pub const ALL: [Self; 2] = [Self::Smooth, Self::Pixelated];

    /// This policy's index into a source's bind groups.
    pub fn index(self) -> usize {
        match self {
            Self::Smooth => 0,
            Self::Pixelated => 1,
        }
    }
}

/// Where an image batch's pixels come from.
///
/// A catalog key names an image the asset server loads once and paint keeps.
/// A dynamic source has no key at all: its owner hands paint new pixels as it
/// produces them (see [`crate::dynamic_source`]). The gradient ramps are one
/// texture the UI rasterizes for itself (see [`crate::gradient`]), and a
/// gradient image is one gradient it rasterizes whole, to be read where an
/// image is expected. All of them draw through the same image pipeline; only
/// the bind group they resolve to differs, which is why they are one keyspace
/// rather than several tables.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum UiImageSource {
    /// A catalog key: an image path, or a sprite key a resolver understands.
    Asset(String),
    /// A per-frame source one mounted element owns.
    Dynamic(crate::dynamic_source::UiDynamicSourceId),
    /// Every gradient ramp the UI has rasterized, stacked in one texture. There
    /// is at most one, so it names itself.
    GradientRamps,
    /// One gradient rasterized at one size, which is how a gradient masks.
    Gradient(crate::gradient::UiGradientImage),
}

impl UiImageSource {
    /// The catalog key this source names, or `None` when its pixels do not come
    /// from the catalog at all.
    pub fn asset_key(&self) -> Option<&str> {
        match self {
            Self::Asset(key) => Some(key.as_str()),
            Self::Dynamic(_) | Self::GradientRamps | Self::Gradient(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct UiImageInstance {
    pub source: UiImageSource,
    pub instance: UiTextInstance,
    /// Which vocabulary sizes and places these pixels inside the quad, once the
    /// source's natural size is known.
    pub placement: UiImagePlacement,
    /// How those pixels are filtered. Part of what a batch is, because the
    /// sampler is bound with the texture.
    pub sampler: UiImageSampler,
}

#[derive(Clone, Copy, Debug)]
pub struct UiImageDrawInstance {
    pub instance: UiTextInstance,
    pub placement: UiImagePlacement,
}

/// One gradient quad, as a draw list carries it.
///
/// A gradient states its box the way every other primitive does and names the
/// ramp it samples by row, so the whole frame's gradients share one texture and
/// one bind group. What is left is the part a ramp deliberately does not
/// record: where the colour line runs inside this particular box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiGradientDrawInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Per-corner radii, so a gradient background is bounded by the same
    /// rounded box a flat one is.
    pub corner_radii: [f32; 4],
    /// Multiplied into every texel the ramp yields, which is where opacity
    /// arrives.
    pub color: [f32; 4],
    /// Where the colour line runs inside the quad.
    pub geometry: crate::gradient::GradientGeometry,
    /// The row of the ramp texture this gradient was rasterized into.
    pub ramp_row: u32,
}

/// One gradient quad as paint emits it, before a ramp row exists for it.
///
/// The whole normalized gradient travels with the quad because a row is not a
/// property of the element: rows are handed out by the store while a frame's
/// draw list is assembled, and a quad cached across frames has to be able to
/// ask for its row again. What the store answers becomes the
/// [`UiGradientDrawInstance`] this turns into.
#[derive(Clone, Debug, PartialEq)]
pub struct UiGradientQuad {
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Per-corner radii, so a gradient background is bounded by the same
    /// rounded box a flat one is.
    pub corner_radii: [f32; 4],
    /// Multiplied into every texel the ramp yields, which is where opacity
    /// arrives.
    pub color: [f32; 4],
    pub gradient: crate::gradient::NormalizedGradient,
}

/// A linear gradient's colour line: a vector to project onto.
pub const UI_GRADIENT_LINEAR: u32 = 0;

/// A radial gradient's colour line: two radii to measure a distance in.
pub const UI_GRADIENT_RADIAL: u32 = 1;

/// A conic gradient's colour line: a direction to measure an angle from.
pub const UI_GRADIENT_CONIC: u32 = 2;

/// GPU-ready gradient instance.
///
/// The colour line is resolved against the quad on the CPU, so the shader is
/// left with one projection, distance or angle and a texture read. Every
/// geometry is the same instance because they differ only in how `origin` and
/// `extent` are read, which is one branch rather than another pipeline.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiGradientGpuInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub corner_radii: [f32; 4],
    pub color: [f32; 4],
    /// Position zero of the colour line, in the quad's own pixels.
    pub origin: [f32; 2],
    /// Position one, relative to the origin: a vector along the line for a
    /// linear gradient, two radii for a radial one, and for a conic one the
    /// unit direction the turn starts and ends in.
    pub extent: [f32; 2],
    /// [`UI_GRADIENT_LINEAR`], [`UI_GRADIENT_RADIAL`] or [`UI_GRADIENT_CONIC`].
    pub kind: u32,
    /// The row of the ramp texture this gradient was rasterized into.
    pub ramp_row: u32,
    pub _padding: [u32; 2],
}

/// GPU-ready image instance. Background fitting is resolved on the CPU once
/// the source image's natural size is known; the shader only clips and maps a
/// pixel to the resolved tile grid.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiImageGpuInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
    /// First tile origin relative to the image quad.
    pub tile_origin: [f32; 2],
    pub tile_size: [f32; 2],
    /// Gap following each tile. Zero for `repeat`, `round`, and `no-repeat`.
    pub tile_spacing: [f32; 2],
    /// Per-axis shader mode: 0 = no-repeat, 1 = repeating tile grid.
    pub repeat_mode: [u32; 2],
}

impl UiImageGpuInstance {
    pub fn direct(instance: UiTextInstance) -> Self {
        Self {
            position: instance.position,
            size: instance.size,
            uv_min: instance.uv_min,
            uv_max: instance.uv_max,
            color: instance.color,
            tile_origin: [0.0, 0.0],
            tile_size: instance.size,
            tile_spacing: [0.0, 0.0],
            repeat_mode: [0, 0],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiShadowInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radius: f32,
    pub blur_radius: f32,
    pub inset: f32, // 0.0 = outset, 1.0 = inset
    pub _padding: f32,
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;

/// What one step of resolving an isolated layer needs.
///
/// A layer's surface is drawn back into whatever the layer sits in, so `view`
/// is that parent's own view matrix and `dest` is the layer's bounds in the
/// parent's space. The two together are why a nested layer needs nothing a top
/// level one does not: the parent's matrix carries the parent's own origin, and
/// the bounds are stated against it either way.
///
/// `uv` exists because a surface is padded up to a block and the layer only
/// drew into the corner of it. It is the one field both steps read: a blur
/// treats everything outside it as the nothing that is there, so a layer fades
/// into its own padding instead of smearing along the edge of it.
///
/// Each pass uses either `color` and `params` or one separable `blur` step. A
/// shadow pass reads its tint from the first row of `color` and its offset
/// from the first two of `blur`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiCompositeUniform {
    /// Column-major, the way every UI view matrix is.
    pub view: [f32; 16],
    /// `[x, y, width, height]` in the parent's space.
    pub dest: [f32; 4],
    /// `[u_min, v_min, u_max, v_max]` of the surface.
    pub uv: [f32; 4],
    /// The mask region corresponding to the cropped source bounds.
    pub mask_uv: [f32; 4],
    /// The layer's colour transform, a row per channel: weights then offset.
    pub color: [[f32; 4]; 3],
    /// `[alpha multiplier, mask mode, blend mode, 0]`.
    pub params: [f32; 4],
    /// One blur step: `[du, dv, deviation in steps, taps either side]`.
    pub blur: [f32; 4],
}

/// Which way one half of a separable blur walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiBlurAxis {
    Across,
    Down,
}

/// The most taps one blur pass takes on each side of a pixel.
///
/// A wide blur is spread over the same taps rather than more of them: the step
/// between them grows and the kernel is sampled at that spacing, which costs a
/// fixed amount per pixel however far the blur reaches.
const MAX_BLUR_TAPS: f32 = 32.0;

/// How far a Gaussian is worth reading, in standard deviations.
const BLUR_REACH: f32 = 3.0;

impl UiCompositeUniform {
    /// The composite of a layer that drew `content` pixels into a `surface`
    /// sized texture, landing at `dest` under `view`, with `effect` applied.
    pub fn new(
        view: [f32; 16],
        dest: [f32; 4],
        content: (u32, u32),
        surface: (u32, u32),
        effect: &crate::layer::UiLayerComposite,
    ) -> Self {
        Self {
            view,
            dest,
            uv: content_uv(content, surface),
            mask_uv: [0.0, 0.0, 1.0, 1.0],
            color: effect.color,
            params: [
                effect.alpha,
                effect.mask_mode(),
                effect.blend.shader_code(),
                0.0,
            ],
            blur: [0.0; 4],
        }
    }

    /// One half of the separable blur that precedes such a composite.
    ///
    /// Nothing but `uv` and `blur` is read by it: the pass covers its whole
    /// attachment, so it needs no projection and no destination.
    pub fn blur(
        content: (u32, u32),
        surface: (u32, u32),
        axis: UiBlurAxis,
        deviation: f32,
    ) -> Self {
        let reach = (BLUR_REACH * deviation).ceil().max(1.0);
        let spacing = (reach / MAX_BLUR_TAPS).ceil().max(1.0);
        let taps = (reach / spacing).ceil().max(1.0);
        let extent = match axis {
            UiBlurAxis::Across => surface.0,
            UiBlurAxis::Down => surface.1,
        }
        .max(1) as f32;
        let step = spacing / extent;
        let (du, dv) = match axis {
            UiBlurAxis::Across => (step, 0.0),
            UiBlurAxis::Down => (0.0, step),
        };
        Self {
            view: [0.0; 16],
            dest: [0.0; 4],
            uv: content_uv(content, surface),
            mask_uv: [0.0, 0.0, 1.0, 1.0],
            color: crate::layer::COLOR_IDENTITY,
            params: [1.0, 0.0, 0.0, 0.0],
            blur: [du, dv, deviation / spacing, taps],
        }
    }

    /// The pass that lays a blurred coverage, moved by `offset` surface pixels
    /// and painted in straight linear `color`, beneath what was drawn before
    /// the blur.
    pub fn shadow(
        content: (u32, u32),
        surface: (u32, u32),
        offset: [f32; 2],
        color: [f32; 4],
    ) -> Self {
        let mut tint = crate::layer::COLOR_IDENTITY;
        tint[0] = color;
        Self {
            view: [0.0; 16],
            dest: [0.0; 4],
            uv: content_uv(content, surface),
            mask_uv: [0.0, 0.0, 1.0, 1.0],
            color: tint,
            params: [1.0, 0.0, 0.0, 0.0],
            blur: [
                offset[0] / surface.0.max(1) as f32,
                offset[1] / surface.1.max(1) as f32,
                0.0,
                0.0,
            ],
        }
    }
}

/// The corner of a padded surface that `content` pixels occupy.
fn content_uv(content: (u32, u32), surface: (u32, u32)) -> [f32; 4] {
    let width = surface.0.max(1) as f32;
    let height = surface.1.max(1) as f32;
    [
        0.0,
        0.0,
        (content.0 as f32 / width).clamp(0.0, 1.0),
        (content.1 as f32 / height).clamp(0.0, 1.0),
    ]
}
