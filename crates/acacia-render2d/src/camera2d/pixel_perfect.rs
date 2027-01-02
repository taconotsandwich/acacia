//! Pixel-perfect virtual resolution, framing, and texel-grid snapping for [`Camera2D`](super::Camera2D).

use acacia_render::{CameraViewport, CameraViewportPixels};
use glam::Vec2;

use super::{Camera2D, PixelsPerUnit, ScreenSize};

pub(crate) const DEFAULT_REFERENCE_WIDTH: u32 = 320;
pub(crate) const DEFAULT_REFERENCE_HEIGHT: u32 = 180;
/// Raw wire and storage sentinel for an unset optional `Camera2D` setting
/// (`None` in Rust, `null` in C#), meaning "inherit from the project's 2D
/// renderer asset".
pub(crate) const UNSET_RAW: u8 = u8::MAX;

pub(crate) const fn default_reference_resolution() -> [u32; 2] {
    [DEFAULT_REFERENCE_WIDTH, DEFAULT_REFERENCE_HEIGHT]
}

pub(crate) const fn default_unset_raw() -> u8 {
    UNSET_RAW
}

/// Project-wide default pixel-perfect settings applied by the active quality
/// level's default `AcaciaRenderer2DAsset`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PixelPerfectDefaults {
    pub pixel_snap_mode: PixelSnapMode,
    pub upscale_filter: PixelUpscaleFilter,
}

impl acacia_core::Resource for PixelPerfectDefaults {}

/// Project-wide 2D camera defaults read together from the world:
/// [`PixelsPerUnit`], default [`PixelSnapMode`], and default
/// [`PixelUpscaleFilter`].
///
/// This is the single place that resolves a [`Camera2D`]'s effective snap mode
/// and upscale filter (the camera's override if set, otherwise the project
/// default).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Render2DSettings {
    pub ppu: PixelsPerUnit,
    pub pixel_snap_mode: PixelSnapMode,
    pub upscale_filter: PixelUpscaleFilter,
}

impl Render2DSettings {
    /// Read the current project-wide 2D settings from `world`.
    pub fn from_world(world: &acacia_ecs::World) -> Self {
        Self::from_resources(
            world.get_resource::<PixelsPerUnit>().as_deref(),
            world.get_resource::<PixelPerfectDefaults>().as_deref(),
        )
    }

    /// Build settings from optional world resources, using built-in defaults
    /// for any absent resource.
    pub fn from_resources(ppu: Option<&PixelsPerUnit>, defaults: Option<&PixelPerfectDefaults>) -> Self {
        let ppu = ppu.copied().unwrap_or_default();
        let defaults = defaults.copied().unwrap_or_default();
        Self {
            ppu,
            pixel_snap_mode: defaults.pixel_snap_mode,
            upscale_filter: defaults.upscale_filter,
        }
    }

    /// Build settings from `ppu` with built-in pixel-perfect defaults
    /// (`PixelSnapMode::None`, `PixelUpscaleFilter::Nearest`).
    pub const fn from_ppu(ppu: PixelsPerUnit) -> Self {
        Self {
            ppu,
            pixel_snap_mode: PixelSnapMode::None,
            upscale_filter: PixelUpscaleFilter::Nearest,
        }
    }

    /// Effective [`PixelSnapMode`] for `camera`: its own override, else the
    /// project default.
    #[inline]
    pub const fn resolve_pixel_snap_mode(&self, camera: &Camera2D) -> PixelSnapMode {
        match camera.pixel_snap_mode() {
            Some(mode) => mode,
            None => self.pixel_snap_mode,
        }
    }

    /// Effective [`PixelUpscaleFilter`] for `camera`: its own override, else
    /// the project default.
    #[inline]
    pub const fn resolve_upscale_filter(&self, camera: &Camera2D) -> PixelUpscaleFilter {
        match camera.upscale_filter() {
            Some(filter) => filter,
            None => self.upscale_filter,
        }
    }
}

/// How a [`Camera2D`] sizes its projection and render target.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum PixelScalingMode {
    /// Continuous orthographic view sized from the target viewport, [`PixelsPerUnit`] and
    /// [`Camera2D::zoom`].
    #[default]
    Free,
    /// Renders into an explicit virtual render target derived from
    /// [`Camera2D::reference_resolution`] and [`Camera2D::framing_mode`], then composites into the
    /// output viewport with [`Camera2D::upscale_filter`] (letterbox or pillarbox bars take the
    /// camera's background colour).
    PixelPerfectViewport,
    /// Renders at output resolution with an integer pixel zoom multiplier derived from
    /// [`Camera2D::reference_resolution`] and [`Camera2D::framing_mode`].
    PixelPerfectDirect,
}

/// How a pixel-perfect [`Camera2D`] fits [`Camera2D::reference_resolution`] into an output
/// viewport of a different aspect ratio.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum PixelFramingMode {
    /// Preserves the exact reference resolution, centring the active view with letterbox or
    /// pillarbox bars at the largest fitting integer scale (or aspect-preserving scale when the
    /// output is smaller than the reference resolution).
    #[default]
    Letterbox,
    /// Fills the output viewport without bars by expanding the visible world area beyond the
    /// reference resolution along the wider axis.
    Expand,
    /// Fills the output viewport without bars by cropping the reference resolution along the
    /// narrower axis.
    Crop,
    /// Stretches the reference resolution across the output viewport without bars.
    Stretch,
}

/// How a [`Camera2D`] quantizes positions to its world texel grid.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum PixelSnapMode {
    /// No quantization; camera and sprite vertices move smoothly across subpixels.
    #[default]
    None,
    /// Snaps the camera's projection origin to integer multiples of the camera's texel step.
    Transform,
    /// Snaps both the camera's projection origin and rendered sprite quad vertices to integer
    /// multiples of the camera's texel step (affects sprites only; tilemaps, 2D terrain, lines,
    /// particles and text are not vertex-snapped).
    Vertex,
}

/// How a [`Camera2D`] filters its intermediate render target when upscaling into the output
/// viewport.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum PixelUpscaleFilter {
    /// Exact integer texel sampling (`floor(uv * dims)`), keeping pixel art crisp.
    #[default]
    Nearest,
    /// Analytical box-overlap anti-shimmer filter: exact nearest at integer scales and inside
    /// texel interiors, 1-screen-pixel linear transitions across texel boundaries at fractional
    /// scales, and smooth bilinear below `1x`.
    SharpBilinear,
    /// Smooth hardware bilinear interpolation across texels.
    Linear,
}

pub(crate) const fn scaling_mode_from_raw(raw: u8) -> PixelScalingMode {
    match raw {
        0 => PixelScalingMode::Free,
        1 => PixelScalingMode::PixelPerfectViewport,
        2 => PixelScalingMode::PixelPerfectDirect,
        _ => PixelScalingMode::Free,
    }
}

pub(crate) const fn scaling_mode_to_raw(mode: PixelScalingMode) -> u8 {
    match mode {
        PixelScalingMode::Free => 0,
        PixelScalingMode::PixelPerfectViewport => 1,
        PixelScalingMode::PixelPerfectDirect => 2,
    }
}

pub(crate) const fn framing_mode_from_raw(raw: u8) -> PixelFramingMode {
    match raw {
        0 => PixelFramingMode::Letterbox,
        1 => PixelFramingMode::Expand,
        2 => PixelFramingMode::Crop,
        3 => PixelFramingMode::Stretch,
        _ => PixelFramingMode::Letterbox,
    }
}

pub(crate) const fn framing_mode_to_raw(mode: PixelFramingMode) -> u8 {
    match mode {
        PixelFramingMode::Letterbox => 0,
        PixelFramingMode::Expand => 1,
        PixelFramingMode::Crop => 2,
        PixelFramingMode::Stretch => 3,
    }
}

pub(crate) const fn pixel_snap_mode_from_raw(raw: u8) -> Option<PixelSnapMode> {
    match raw {
        0 => Some(PixelSnapMode::None),
        1 => Some(PixelSnapMode::Transform),
        2 => Some(PixelSnapMode::Vertex),
        _ => None,
    }
}

pub(crate) const fn pixel_snap_mode_to_raw(mode: Option<PixelSnapMode>) -> u8 {
    match mode {
        Some(PixelSnapMode::None) => 0,
        Some(PixelSnapMode::Transform) => 1,
        Some(PixelSnapMode::Vertex) => 2,
        None => UNSET_RAW,
    }
}

pub(crate) const fn upscale_filter_from_raw(raw: u8) -> Option<PixelUpscaleFilter> {
    match raw {
        0 => Some(PixelUpscaleFilter::Nearest),
        1 => Some(PixelUpscaleFilter::SharpBilinear),
        2 => Some(PixelUpscaleFilter::Linear),
        _ => None,
    }
}

pub(crate) const fn upscale_filter_to_raw(filter: Option<PixelUpscaleFilter>) -> u8 {
    match filter {
        Some(PixelUpscaleFilter::Nearest) => 0,
        Some(PixelUpscaleFilter::SharpBilinear) => 1,
        Some(PixelUpscaleFilter::Linear) => 2,
        None => UNSET_RAW,
    }
}

pub(crate) const fn to_output_upscale_filter(filter: PixelUpscaleFilter) -> acacia_render::engine::OutputUpscaleFilter {
    match filter {
        PixelUpscaleFilter::Nearest => acacia_render::engine::OutputUpscaleFilter::Nearest,
        PixelUpscaleFilter::SharpBilinear => acacia_render::engine::OutputUpscaleFilter::SharpBilinear,
        PixelUpscaleFilter::Linear => acacia_render::engine::OutputUpscaleFilter::Linear,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera2DProjection {
    pub active_viewport: CameraViewport,
    pub active_pixels: CameraViewportPixels,
    pub base_pixels: CameraViewportPixels,
    pub render_extent: Option<(u32, u32)>,
    pub half_extents: (f32, f32),
    pub visible_half_extents: (f32, f32),
    pub unit_half_extents: (f32, f32),
    pub center: Vec2,
    pub visible_center: Vec2,
    pub vertex_pixel_snap: [f32; 4],
    pub upscale_source_uv: [f32; 4],
    pub pixel_snap_mode: PixelSnapMode,
    pub upscale_filter: PixelUpscaleFilter,
}

fn letterbox_pixels(base: CameraViewportPixels, ref_w: u32, ref_h: u32) -> CameraViewportPixels {
    let scale_int = (base.width / ref_w).min(base.height / ref_h);
    let (aw, ah) = if scale_int >= 1 {
        (ref_w * scale_int, ref_h * scale_int)
    } else {
        let scale = (base.width as f32 / ref_w as f32).min(base.height as f32 / ref_h as f32);
        (
            ((ref_w as f32 * scale).round() as u32).clamp(1, base.width),
            ((ref_h as f32 * scale).round() as u32).clamp(1, base.height),
        )
    };
    CameraViewportPixels {
        x: base.x + (base.width - aw) / 2,
        y: base.y + (base.height - ah) / 2,
        width: aw,
        height: ah,
    }
}

pub(crate) fn output_is_capture(world: &acacia_ecs::World) -> bool {
    world
        .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
        .is_some_and(|output| output.capture)
}

pub(crate) fn resolve_camera_2d_projection(
    cam2d: &Camera2D,
    cam_position: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
) -> Camera2DProjection {
    resolve_camera_2d_projection_for_output(cam2d, cam_position, screen, settings, false)
}

pub(crate) fn resolve_camera_2d_projection_for_output(
    cam2d: &Camera2D,
    cam_position: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
    capture: bool,
) -> Camera2DProjection {
    let target_w = screen.width().max(1);
    let target_h = screen.height().max(1);
    let sanitized_vp = cam2d.viewport().sanitized();
    let base_pixels = acacia_render::engine::viewport_pixel_rect(sanitized_vp, target_w, target_h);
    let zoom = cam2d.zoom.abs().max(f32::EPSILON);
    let ppu_val = settings.ppu.value();
    let ref_w = cam2d.reference_resolution[0].max(1);
    let ref_h = cam2d.reference_resolution[1].max(1);

    let (active_pixels, render_extent, unit_half_extents) = match cam2d.scaling_mode() {
        PixelScalingMode::Free => {
            let unit_h = base_pixels.height as f32 / (2.0 * ppu_val);
            let unit_w = unit_h * (base_pixels.width as f32 / base_pixels.height as f32);
            (base_pixels, None, (unit_w, unit_h))
        }
        PixelScalingMode::PixelPerfectViewport => {
            let (active_px, vw, vh) = match cam2d.framing_mode() {
                PixelFramingMode::Letterbox => (letterbox_pixels(base_pixels, ref_w, ref_h), ref_w, ref_h),
                PixelFramingMode::Expand => {
                    let scale = (base_pixels.width as f32 / ref_w as f32)
                        .min(base_pixels.height as f32 / ref_h as f32)
                        .max(f32::EPSILON);
                    let vw = ((base_pixels.width as f32 / scale).round() as u32).max(1);
                    let vh = ((base_pixels.height as f32 / scale).round() as u32).max(1);
                    (base_pixels, vw, vh)
                }
                PixelFramingMode::Crop => {
                    let scale = (base_pixels.width as f32 / ref_w as f32)
                        .max(base_pixels.height as f32 / ref_h as f32)
                        .max(f32::EPSILON);
                    let vw = ((base_pixels.width as f32 / scale).round() as u32).clamp(1, ref_w);
                    let vh = ((base_pixels.height as f32 / scale).round() as u32).clamp(1, ref_h);
                    (base_pixels, vw, vh)
                }
                PixelFramingMode::Stretch => (base_pixels, ref_w, ref_h),
            };
            let unit_w = vw as f32 / (2.0 * ppu_val);
            let unit_h = vh as f32 / (2.0 * ppu_val);
            (active_px, Some((vw, vh)), (unit_w, unit_h))
        }
        PixelScalingMode::PixelPerfectDirect => match cam2d.framing_mode() {
            PixelFramingMode::Letterbox => {
                let active_px = letterbox_pixels(base_pixels, ref_w, ref_h);
                let unit_w = ref_w as f32 / (2.0 * ppu_val);
                let unit_h = ref_h as f32 / (2.0 * ppu_val);
                (active_px, None, (unit_w, unit_h))
            }
            PixelFramingMode::Expand => {
                let k = (base_pixels.width / ref_w).min(base_pixels.height / ref_h).max(1) as f32;
                let unit_w = base_pixels.width as f32 / (2.0 * ppu_val * k);
                let unit_h = base_pixels.height as f32 / (2.0 * ppu_val * k);
                (base_pixels, None, (unit_w, unit_h))
            }
            PixelFramingMode::Crop => {
                let k = base_pixels
                    .width
                    .div_ceil(ref_w)
                    .max(base_pixels.height.div_ceil(ref_h))
                    .max(1) as f32;
                let unit_w = base_pixels.width as f32 / (2.0 * ppu_val * k);
                let unit_h = base_pixels.height as f32 / (2.0 * ppu_val * k);
                (base_pixels, None, (unit_w, unit_h))
            }
            PixelFramingMode::Stretch => {
                let unit_w = ref_w as f32 / (2.0 * ppu_val);
                let unit_h = ref_h as f32 / (2.0 * ppu_val);
                (base_pixels, None, (unit_w, unit_h))
            }
        },
    };

    let active_viewport = if active_pixels == base_pixels {
        sanitized_vp
    } else {
        CameraViewport {
            x: active_pixels.x as f32 / target_w as f32,
            y: active_pixels.y as f32 / target_h as f32,
            width: active_pixels.width as f32 / target_w as f32,
            height: active_pixels.height as f32 / target_h as f32,
        }
        .sanitized()
    };

    let half_w = unit_half_extents.0 / zoom;
    let half_h = unit_half_extents.1 / zoom;
    let step = 1.0 / (ppu_val * zoom);
    let snap_mode = settings.resolve_pixel_snap_mode(cam2d);
    let upscale_filter = settings.resolve_upscale_filter(cam2d);
    if cam2d.scaling_mode() == PixelScalingMode::PixelPerfectViewport
        && cam2d.smooth_camera()
        && cam_position.is_finite()
        && step > 0.0
        && let Some((vw, vh)) = render_extent
    {
        let vis_min_x = cam_position.x - half_w;
        let vis_min_y = cam_position.y - half_h;
        let base_min_x = ((vis_min_x / step) + 0.5).floor() * step;
        let base_min_y = ((vis_min_y / step) + 0.5).floor() * step;
        if capture {
            let snap_uniform = if snap_mode == PixelSnapMode::Vertex {
                [base_min_x, base_min_y, step, step]
            } else {
                [0.0; 4]
            };
            return Camera2DProjection {
                active_viewport,
                active_pixels,
                base_pixels,
                render_extent: Some((vw, vh)),
                half_extents: (half_w, half_h),
                visible_half_extents: (half_w, half_h),
                unit_half_extents,
                center: cam_position,
                visible_center: cam_position,
                vertex_pixel_snap: snap_uniform,
                upscale_source_uv: [0.0, 0.0, 1.0, 1.0],
                pixel_snap_mode: snap_mode,
                upscale_filter,
            };
        }
        let ow = vw.saturating_add(2);
        let oh = vh.saturating_add(2);
        let rem_x = ((vis_min_x - base_min_x) / step).clamp(-0.5, 0.5);
        let rem_y = ((vis_min_y - base_min_y) / step).clamp(-0.5, 0.5);
        let render_min_x = base_min_x - step;
        let render_min_y = base_min_y - step;
        let render_half_w = (ow as f32) / (2.0 * ppu_val * zoom);
        let render_half_h = (oh as f32) / (2.0 * ppu_val * zoom);
        let render_center = Vec2::new(render_min_x + render_half_w, render_min_y + render_half_h);
        let (ow_f, oh_f) = (ow as f32, oh as f32);
        let upscale_source_uv = [
            (1.0 + rem_x) / ow_f,
            (1.0 - rem_y) / oh_f,
            (1.0 + vw as f32 + rem_x) / ow_f,
            (1.0 + vh as f32 - rem_y) / oh_f,
        ];
        let snap_uniform = if snap_mode == PixelSnapMode::Vertex {
            [render_min_x, render_min_y, step, step]
        } else {
            [0.0; 4]
        };
        return Camera2DProjection {
            active_viewport,
            active_pixels,
            base_pixels,
            render_extent: Some((ow, oh)),
            half_extents: (render_half_w, render_half_h),
            visible_half_extents: (half_w, half_h),
            unit_half_extents,
            center: render_center,
            visible_center: cam_position,
            vertex_pixel_snap: snap_uniform,
            upscale_source_uv,
            pixel_snap_mode: snap_mode,
            upscale_filter,
        };
    }

    let (center, vertex_pixel_snap) = if snap_mode != PixelSnapMode::None && cam_position.is_finite() && step > 0.0 {
        let snap_axis = |coord: f32| ((coord / step) + 0.5 + (1.0 / 64.0)).floor() * step;
        let min_x = snap_axis(cam_position.x - half_w);
        let min_y = snap_axis(cam_position.y - half_h);
        let snapped = Vec2::new(min_x + half_w, min_y + half_h);
        let snap_uniform = if snap_mode == PixelSnapMode::Vertex {
            [min_x, min_y, step, step]
        } else {
            [0.0; 4]
        };
        (snapped, snap_uniform)
    } else {
        (cam_position, [0.0; 4])
    };

    Camera2DProjection {
        active_viewport,
        active_pixels,
        base_pixels,
        render_extent,
        half_extents: (half_w, half_h),
        visible_half_extents: (half_w, half_h),
        unit_half_extents,
        center,
        visible_center: center,
        vertex_pixel_snap,
        upscale_source_uv: [0.0, 0.0, 1.0, 1.0],
        pixel_snap_mode: snap_mode,
        upscale_filter,
    }
}
