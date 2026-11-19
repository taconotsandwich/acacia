//! Reusable curve editing on `<vector-path>`: point selection, insertion,
//! deletion, dragging, snapping and interpolation.
//!
//! The control knows nothing about what a curve means. A [`CurveDomain`]
//! supplies the units, the ranges, the interpolations and the evaluation, so
//! what is drawn is what the domain's runtime evaluates. Points live in domain
//! units and a [`CurveView`] only maps them to pixels: display zoom has no way
//! to reach a value.
//!
//! A gesture previews on the control and reaches the document once, when it
//! ends, as one [`CurveEdit`]. Cancelling restores the curve the gesture began
//! on. The domain writes the edit through whichever journaled route owns its
//! document, so one drag is one undo entry.

mod editor;
mod present;

pub use editor::{CurveEdit, CurveEditKind, CurveEditor};
pub use present::bind_curve;

use acacia_ui_api::UiPropertyId;

/// One key of a curve, in the domain's units. `interpolation` shapes the span
/// from this point to the next one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint<I> {
    pub x: f64,
    pub y: f64,
    pub interpolation: I,
}

impl<I> CurvePoint<I> {
    pub fn new(x: f64, y: f64, interpolation: I) -> Self {
        Self {
            x,
            y,
            interpolation,
        }
    }
}

/// One axis of a curve, in the domain's units.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveAxis {
    /// The closed interval a value on this axis may hold, low first.
    pub range: [f64; 2],
    /// The grid a dragged value lands on, when the axis has one.
    pub snap: Option<f64>,
    /// What the axis counts, as the readout spells it.
    pub unit: String,
}

impl CurveAxis {
    pub fn new(range: [f64; 2], unit: impl Into<String>) -> Self {
        Self {
            range,
            snap: None,
            unit: unit.into(),
        }
    }

    pub fn with_snap(mut self, step: f64) -> Self {
        self.snap = Some(step);
        self
    }

    fn span(&self) -> f64 {
        self.range[1] - self.range[0]
    }

    fn check(&self, name: &str) -> Result<(), String> {
        let [low, high] = self.range;
        if !low.is_finite() || !high.is_finite() || low >= high {
            return Err(format!(
                "The curve's {name} range must be finite and rising"
            ));
        }
        if self
            .snap
            .is_some_and(|step| !step.is_finite() || step <= 0.0)
        {
            return Err(format!("The curve's {name} snap step must be positive"));
        }
        Ok(())
    }

    fn clamped(&self, value: f64) -> f64 {
        value.clamp(self.range[0], self.range[1])
    }

    fn snapped(&self, value: f64) -> f64 {
        let value = self
            .snap
            .map_or(value, |step| (value / step).round() * step);
        self.clamped(value)
    }
}

/// What a curve means: everything about it the control does not decide.
pub trait CurveDomain: 'static {
    /// How the span after a point is shaped, as the runtime spells it.
    type Interpolation: Copy + PartialEq + 'static;

    fn x_axis(&self) -> CurveAxis;
    fn y_axis(&self) -> CurveAxis;
    /// The interpolations this curve may hold. The first shapes inserted
    /// points where no neighbor decides.
    fn interpolations(&self) -> &[Self::Interpolation];
    /// The runtime's value at `x`. Points are never empty and rise in `x`.
    fn sample(&self, points: &[CurvePoint<Self::Interpolation>], x: f64) -> f64;
    /// The fewest points the curve may hold. Deleting stops here.
    fn min_points(&self) -> usize {
        2
    }
    /// Give the selected point an interpolation. A runtime with one
    /// interpolation per curve writes every point here.
    fn set_interpolation(
        &self,
        points: &mut [CurvePoint<Self::Interpolation>],
        selected: usize,
        interpolation: Self::Interpolation,
    ) {
        points[selected].interpolation = interpolation;
    }
}

/// Where a control lives in its document.
///
/// A window presents through a proxy that cannot read layout, so the surface
/// has an authored pixel size and the handles an authored pool. Under `id`,
/// the document writes:
///
/// - `<id>-surface`, sized `size`, positioning its children and clipping them;
///   dragging it pans the view;
/// - a `<vector-path>` inside it with `data-bind-path="<id>-line"`;
/// - `<id>-point-<n>`, absolutely positioned and `handle` pixels square, for `n`
///   below `capacity`; a selected one gains the class `selected`;
/// - `<id>-insert-<n>`, the same, for `n` below `capacity - 1`, standing on the
///   middle of each span: pressing one inserts a point there and drags it;
/// - `<id>-cancel`, with `data-action` and `data-shortcut="Escape"`, and
///   `<id>-delete`, with `data-action` and `data-shortcut="Delete"`;
/// - `<id>-zoom-in` and `<id>-zoom-out`, with `data-action`;
/// - optionally a text with `data-bind-text="<id>-readout"`.
#[derive(Clone, Debug)]
pub struct CurveSurface {
    pub id: String,
    pub size: [f32; 2],
    pub capacity: usize,
    /// The side of a handle, in pixels: a handle centers on its position.
    pub handle: f32,
    /// The `left` and `top` longhands, from `acacia_ui_style::longhand_id`.
    pub left: UiPropertyId,
    pub top: UiPropertyId,
}

/// Which part of a curve is on screen, and at what size. This is display
/// state: nothing here reaches a point's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveView {
    x: [f64; 2],
    y: [f64; 2],
    size: [f32; 2],
}

impl CurveView {
    fn whole(x: &CurveAxis, y: &CurveAxis, size: [f32; 2]) -> Self {
        Self {
            x: x.range,
            y: y.range,
            size,
        }
    }

    /// The visible interval on each axis, low first.
    pub fn visible(&self) -> ([f64; 2], [f64; 2]) {
        (self.x, self.y)
    }

    /// Pixels per domain unit on each axis.
    pub fn scale(&self) -> [f64; 2] {
        [
            f64::from(self.size[0]) / (self.x[1] - self.x[0]),
            f64::from(self.size[1]) / (self.y[1] - self.y[0]),
        ]
    }

    /// Where a domain position lands on the surface. Values rise upward.
    pub fn to_pixel(&self, x: f64, y: f64) -> [f32; 2] {
        let [scale_x, scale_y] = self.scale();
        [
            ((x - self.x[0]) * scale_x) as f32,
            ((self.y[1] - y) * scale_y) as f32,
        ]
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        (self.x[0]..=self.x[1]).contains(&x) && (self.y[0]..=self.y[1]).contains(&y)
    }

    /// Scale the visible span around its center, staying inside the axes.
    fn zoom(&mut self, factor: f64, x: &CurveAxis, y: &CurveAxis) {
        self.x = zoomed(self.x, factor, x);
        self.y = zoomed(self.y, factor, y);
    }

    /// Slide the visible span by a pixel distance, staying inside the axes.
    fn pan(&mut self, pixels: [f32; 2], x: &CurveAxis, y: &CurveAxis) {
        let [scale_x, scale_y] = self.scale();
        self.x = slid(self.x, -f64::from(pixels[0]) / scale_x, x);
        self.y = slid(self.y, f64::from(pixels[1]) / scale_y, y);
    }
}

/// The closest a view may come to one value: past this a pixel stops meaning
/// anything an author could tell apart.
const MAX_ZOOM: f64 = 4096.0;

/// How near an end of its axis, as a share of the axis, a view counts as
/// standing on it. A key on that end must not fall a rounding error outside.
const REACHED: f64 = 1e-9;

fn zoomed(visible: [f64; 2], factor: f64, axis: &CurveAxis) -> [f64; 2] {
    let span = ((visible[1] - visible[0]) / factor).clamp(axis.span() / MAX_ZOOM, axis.span());
    let center = (visible[0] + visible[1]) / 2.0;
    placed(center - span / 2.0, span, axis)
}

fn slid(visible: [f64; 2], by: f64, axis: &CurveAxis) -> [f64; 2] {
    placed(visible[0] + by, visible[1] - visible[0], axis)
}

fn placed(low: f64, span: f64, axis: &CurveAxis) -> [f64; 2] {
    let [bottom, top] = axis.range;
    let reach = axis.span() * REACHED;
    // Not `clamp`: rounding can put the top of a full span below the range.
    let low = low.min(top - span).max(bottom);
    let high = low + span;
    [
        if low - bottom < reach { bottom } else { low },
        if top - high < reach { top } else { high },
    ]
}
