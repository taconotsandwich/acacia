use acacia_ui_api::{UIBackgroundRepeatStyle, UIImageSampler, UIObjectFit};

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
pub struct UIRectInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    /// Outer corner radii: `[top_left, top_right, bottom_right, bottom_left]`.
    pub corner_radii: [f32; 4],
    /// Per-side border widths `[top, right, bottom, left]`. All zero => solid
    /// fill; any non-zero => border ring.
    pub border_widths: [f32; 4],
}

impl UIRectInstance {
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
    pub fn fill(position: [f32; 2], size: [f32; 2], color: [f32; 4], corner_radii: [f32; 4]) -> Self {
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

/// Visual stroke style per side in [`UIRectBorder`] and `ui_rect.wgsl`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UIBorderStyle {
    #[default]
    Solid = 0,
    Dotted = 1,
    Dashed = 2,
    Double = 3,
    None = 4,
}

/// Per-side border colours (authored sRGB RGBA) and styles (`[top, right,
/// bottom, left]`) attached to a [`UIRectInstance`] via
/// [`crate::UIDrawList::rect_borders`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIRectBorder {
    pub colors: [[f32; 4]; 4],
    pub styles: [UIBorderStyle; 4],
}

impl UIRectBorder {
    /// Four identical border colours with per-side styles.
    pub fn with_styles(color: [f32; 4], styles: [UIBorderStyle; 4]) -> Self {
        Self {
            colors: [color; 4],
            styles,
        }
    }

    /// Per-side border colours (`[top, right, bottom, left]`) with solid lines.
    pub fn with_colors(colors: [[f32; 4]; 4]) -> Self {
        Self {
            colors,
            styles: [UIBorderStyle::Solid; 4],
        }
    }

    /// Full per-side control over border colours and styles.
    pub fn per_side(colors: [[f32; 4]; 4], styles: [UIBorderStyle; 4]) -> Self {
        Self { colors, styles }
    }
}

impl Default for UIRectBorder {
    fn default() -> Self {
        Self {
            colors: [[0.0; 4]; 4],
            styles: [UIBorderStyle::Solid; 4],
        }
    }
}

/// GPU-ready rect/border instance matching `UIRectInstance` in `ui_rect.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIRectGpuInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radii: [f32; 4],
    pub border_widths: [f32; 4],
    pub border_colors: [[f32; 4]; 4],
    pub border_styles: [u32; 4],
}

impl UIRectGpuInstance {
    /// Convert a logical [`UIRectInstance`] and optional per-side [`UIRectBorder`]
    /// descriptor into its GPU storage layout.
    pub fn from_rect(rect: UIRectInstance, border: Option<&UIRectBorder>) -> Self {
        let (border_colors, border_styles) = match border {
            Some(border) => (border.colors, border.styles.map(|style| style as u32)),
            None => ([rect.color; 4], [UIBorderStyle::Solid as u32; 4]),
        };
        Self {
            position: rect.position,
            size: rect.size,
            color: rect.color,
            corner_radii: rect.corner_radii,
            border_widths: rect.border_widths,
            border_colors,
            border_styles,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UITextInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
}

/// GPU storage layout for `shaders/ui/ui_text.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UITextGpuInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
    /// `sdf_params[0]` is the full SDF range in atlas texels (`0.0` for bitmap).
    pub sdf_params: [f32; 4],
}

impl UITextGpuInstance {
    pub fn from_text(instance: UITextInstance, sdf_px_range: f32) -> Self {
        Self {
            position: instance.position,
            size: instance.size,
            uv_min: instance.uv_min,
            uv_max: instance.uv_max,
            color: instance.color,
            sdf_params: [sdf_px_range, 0.0, 0.0, 0.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIImageLength {
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIBackgroundSizeValue {
    Auto,
    Length(UIImageLength),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIBackgroundSize {
    Explicit {
        width: UIBackgroundSizeValue,
        height: UIBackgroundSizeValue,
    },
    Cover,
    Contain,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIBackgroundPositionAxis {
    Offset(UIImageLength),
    Start(UIImageLength),
    End(UIImageLength),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIBackgroundImageLayout {
    pub size: UIBackgroundSize,
    pub position: [UIBackgroundPositionAxis; 2],
    pub repeat: [UIBackgroundRepeatStyle; 2],
}

/// The layout of a replaced element's image: how it is sized, and where the
/// sized image sits in whatever space is left over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIObjectImageLayout {
    pub fit: UIObjectFit,
    pub position: [UIBackgroundPositionAxis; 2],
}

/// Which vocabulary decides an image instance's geometry.
///
/// The three are exhaustive and none of them is a default: replaced content
/// (an `<img>`, or the surface a package attached to an element) is fitted by
/// `object-fit`; a CSS background image is fitted by `background-size` and may
/// repeat; a nine-slice instance was given its quad and its UVs by the code
/// that built it and is fitted by nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UIImagePlacement {
    Object(UIObjectImageLayout),
    Background(UIBackgroundImageLayout),
    Authored,
}

/// Where an image batch's pixels come from.
///
/// A catalog key or an asset id names an image the asset server loads once
/// and paint keeps. A key is what markup writes; an id is what a script holds.
/// A dynamic source has no key at all: its owner hands paint new pixels as it
/// produces them (see [`crate::dynamic_source`]). The gradient ramps are one
/// texture the UI rasterizes for itself (see [`crate::gradient`]), and a
/// gradient image is one gradient it rasterizes whole, to be read where an
/// image is expected. All of them draw through the same image pipeline; only
/// the bind group they resolve to differs, which is why they are one keyspace
/// rather than several tables.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum UIImageSource {
    /// A catalog key: an image path, or a sprite key a resolver understands.
    Key(String),
    /// A catalog asset by id: a texture, or a sprite a resolver understands.
    Id(acacia_core::AssetId),
    /// A per-frame source one mounted element owns.
    Dynamic(crate::dynamic_source::UIDynamicSourceId),
}

impl UIImageSource {
    /// The catalog key this source names, or `None` when it names no key.
    pub fn asset_key(&self) -> Option<&str> {
        match self {
            Self::Key(key) => Some(key.as_str()),
            Self::Id(_) | Self::Dynamic(_) => None,
        }
    }

    /// Whether this source's pixels come from the asset catalog, by key or id.
    pub fn is_catalog(&self) -> bool {
        matches!(self, Self::Key(_) | Self::Id(_))
    }
}

#[derive(Clone, Debug)]
pub struct UIImageInstance {
    pub source: UIImageSource,
    pub instance: UITextInstance,
    /// Which vocabulary sizes and places these pixels inside the quad, once the
    /// source's natural size is known.
    pub placement: UIImagePlacement,
    /// How those pixels are filtered. Part of what a batch is, because the
    /// sampler is bound with the texture.
    pub sampler: UIImageSampler,
}

#[derive(Clone, Copy, Debug)]
pub struct UIImageDrawInstance {
    pub instance: UITextInstance,
    pub placement: UIImagePlacement,
}

/// One gradient quad, as a draw list carries it.
///
/// A gradient states its box the way every other primitive does and names the
/// ramp it samples by row, so the whole frame's gradients share one texture and
/// one bind group. What is left is the part a ramp deliberately does not
/// record: where the colour line runs inside this particular box.
/// One gradient colour stop stored in the GPU gradient-stop storage buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIGradientStopGpu {
    /// Un-premultiplied authored sRGB RGBA (`0..=1`).
    pub color: [f32; 4],
    /// Position along the normalized gradient colour line.
    pub offset: f32,
    pub _padding: [f32; 3],
}

impl From<crate::gradient::NormalizedStop> for UIGradientStopGpu {
    fn from(stop: crate::gradient::NormalizedStop) -> Self {
        Self {
            color: stop.color,
            offset: stop.position,
            _padding: [0.0; 3],
        }
    }
}

/// One gradient quad with resolved stop-buffer range and interpolation metadata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIGradientDrawInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Per-corner radii, so a gradient background is bounded by the same
    /// rounded box a flat one is.
    pub corner_radii: [f32; 4],
    /// Multiplied into every evaluated gradient sample (element opacity).
    pub color: [f32; 4],
    /// Where the colour line runs inside the quad.
    pub geometry: crate::gradient::GradientGeometry,
    /// First index into the frame's [`UIGradientStopGpu`] storage buffer.
    pub stop_start: u32,
    /// Number of stops belonging to this gradient.
    pub stop_count: u32,
    /// Whether the stops repeat periodically along the line.
    pub repeating: bool,
    /// Color space in which stops are interpolated.
    pub color_space: crate::gradient::GradientColorSpace,
}

/// One gradient quad as paint emits it, before stops are packed into the frame buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct UIGradientQuad {
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Per-corner radii, so a gradient background is bounded by the same
    /// rounded box a flat one is.
    pub corner_radii: [f32; 4],
    /// Multiplied into every evaluated gradient sample (element opacity).
    pub color: [f32; 4],
    pub gradient: crate::gradient::NormalizedGradient,
}

/// A linear gradient's colour line: a vector to project onto.
pub const UI_GRADIENT_LINEAR: u32 = 0;

/// A radial gradient's colour line: two radii to measure a distance in.
pub const UI_GRADIENT_RADIAL: u32 = 1;

/// A conic gradient's colour line: a direction to measure an angle from.
pub const UI_GRADIENT_CONIC: u32 = 2;

/// GPU-ready gradient instance evaluated analytically from `gradient_stops`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIGradientGpuInstance {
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
    /// Start index into `gradient_stops` storage buffer.
    pub stop_start: u32,
    /// Number of stops for this gradient.
    pub stop_count: u32,
    /// `1` when repeating (`fract`), `0` when clamped.
    pub repeating: u32,
    /// [`crate::gradient::GradientColorSpace::shader_code`].
    pub color_space: u32,
    pub _padding: [u32; 3],
}

/// GPU-ready image instance. Background fitting is resolved on the CPU once
/// the source image's natural size is known; the shader only clips and maps a
/// pixel to the resolved tile grid.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIImageGpuInstance {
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
    /// Elliptical corner radii `[top_left, top_right, bottom_right, bottom_left]`
    /// along horizontal and vertical axes in local quad pixels.
    pub corner_radii_x: [f32; 4],
    pub corner_radii_y: [f32; 4],
}

impl UIImageGpuInstance {
    pub fn direct(instance: UITextInstance) -> Self {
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
            corner_radii_x: [0.0; 4],
            corner_radii_y: [0.0; 4],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIShadowInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radius: f32,
    pub blur_radius: f32,
    pub inset: f32, // 0.0 = outset, 1.0 = inset
    pub _padding: f32,
}

/// Element cutout/clipping box and corner radii attached to a [`UIShadowInstance`]
/// via [`crate::UIDrawList::shadow_extras`].
///
/// For outset shadows (`inset == 0`), `clip_rect`/`clip_radii` cut out the
/// element's border-box interior so shadows never show behind transparent
/// backgrounds. For inset shadows (`inset == 1`), `clip_rect`/`clip_radii` clip
/// to the element's padding-box while `shape_rect`/`shadow_radii` place the
/// spread-adjusted bright opening.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIShadowExtra {
    pub shape_rect: [f32; 4],
    pub shadow_radii: [f32; 4],
    pub clip_rect: [f32; 4],
    pub clip_radii: [f32; 4],
}

/// GPU-ready box-shadow instance matching `UIShadowInstance` in `ui_shadow.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UIShadowGpuInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub shape_rect: [f32; 4],
    pub shadow_radii: [f32; 4],
    pub clip_rect: [f32; 4],
    pub clip_radii: [f32; 4],
    pub blur_radius: f32,
    pub inset: f32,
    pub has_clip_cutout: f32,
    pub _padding: f32,
}

impl UIShadowGpuInstance {
    /// Convert a logical [`UIShadowInstance`] and optional [`UIShadowExtra`]
    /// cutout/clip metadata into its GPU storage representation.
    pub fn from_shadow(shadow: UIShadowInstance, extra: Option<&UIShadowExtra>) -> Self {
        match extra {
            Some(extra) => Self {
                position: shadow.position,
                size: shadow.size,
                color: shadow.color,
                shape_rect: extra.shape_rect,
                shadow_radii: extra.shadow_radii,
                clip_rect: extra.clip_rect,
                clip_radii: extra.clip_radii,
                blur_radius: shadow.blur_radius,
                inset: shadow.inset,
                has_clip_cutout: 1.0,
                _padding: 0.0,
            },
            None => {
                let pad = if shadow.inset > 0.5 {
                    0.0
                } else {
                    1.5 * shadow.blur_radius.max(0.0)
                };
                Self {
                    position: shadow.position,
                    size: shadow.size,
                    color: shadow.color,
                    shape_rect: [
                        shadow.position[0] + pad,
                        shadow.position[1] + pad,
                        (shadow.size[0] - 2.0 * pad).max(0.0),
                        (shadow.size[1] - 2.0 * pad).max(0.0),
                    ],
                    shadow_radii: [shadow.corner_radius; 4],
                    clip_rect: [0.0; 4],
                    clip_radii: [0.0; 4],
                    blur_radius: shadow.blur_radius,
                    inset: shadow.inset,
                    has_clip_cutout: 0.0,
                    _padding: 0.0,
                }
            }
        }
    }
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
pub struct UICompositeUniform {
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
    /// `[origin.x, origin.y, extent.x, extent.y]` for an analytic gradient mask.
    pub mask_gradient_line: [f32; 4],
    /// `[mask_box_width, mask_box_height]` in canvas pixels.
    pub mask_gradient_size: [f32; 2],
    /// Gradient geometry kind (`UI_GRADIENT_*`).
    pub mask_gradient_kind: u32,
    /// Non-zero when the gradient mask repeats.
    pub mask_gradient_repeating: u32,
    /// `[stop_start, stop_count, color_space, 0]`. When `stop_count > 0`, the
    /// mask evaluates analytically from `gradient_stops`.
    pub mask_gradient_stops: [u32; 4],
    /// Canvas-space quad bounds corresponding to `dest` (`mask_origin` lookup).
    pub mask_dest: [f32; 4],
    /// Matrix projecting canvas coordinates back into element-local space.
    pub mask_inverse: [f32; 16],
    /// Mask positioning area (`mask-origin`) in element-local space.
    pub mask_origin: [f32; 4],
    /// Mask painting clip box (`mask-clip`) in element-local space.
    pub mask_clip: [f32; 4],
    /// Tiling origin relative to `mask_origin.xy`.
    pub mask_tile_origin: [f32; 2],
    /// Concrete tile dimensions in element-local units.
    pub mask_tile_size: [f32; 2],
    /// Gap between repeated tiles when `mask-repeat: space` applies.
    pub mask_tile_spacing: [f32; 2],
    /// `[repeat_x, repeat_y]` (`1` = repeating, `0` = single tile).
    pub mask_repeat_mode: [u32; 2],
    /// `[use_placement, clip_enabled, 0, 0]`.
    pub mask_flags: [u32; 4],
}

/// Which way one half of a separable blur walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIBlurAxis {
    Across,
    Down,
}

impl UICompositeUniform {
    /// The composite of a layer that drew `content` pixels into a `surface`
    /// sized texture, landing at `dest` under `view`, with `effect` applied.
    pub fn new(
        view: [f32; 16],
        dest: [f32; 4],
        content: (u32, u32),
        surface: (u32, u32),
        effect: &crate::layer::UILayerComposite,
    ) -> Self {
        Self {
            view,
            dest,
            uv: content_uv(content, surface),
            mask_uv: [0.0, 0.0, 1.0, 1.0],
            color: effect.color,
            params: [effect.alpha, effect.mask_mode(), effect.blend.shader_code(), 0.0],
            mask_gradient_line: [0.0; 4],
            mask_gradient_size: [0.0; 2],
            mask_gradient_kind: 0,
            mask_gradient_repeating: 0,
            mask_gradient_stops: [0; 4],
            mask_dest: [0.0; 4],
            mask_inverse: [
                1.0, 0.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                0.0, 0.0, 0.0, 1.0, //
            ],
            mask_origin: [0.0; 4],
            mask_clip: [0.0; 4],
            mask_tile_origin: [0.0; 2],
            mask_tile_size: [0.0; 2],
            mask_tile_spacing: [0.0; 2],
            mask_repeat_mode: [0; 2],
            mask_flags: [0; 4],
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
