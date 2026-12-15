use super::{CurveAxis, CurveDomain, CurvePoint, CurveSurface, CurveView};
use acacia_ui_api::UiDocumentInstanceId;
use std::fmt::{self, Write as _};

/// Why constructing or editing a [`CurveEditor`] failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveEditorError {
    InvalidAxisRange { axis: &'static str },
    InvalidAxisSnap { axis: &'static str },
    EmptyInterpolations,
    ZeroMinPoints,
    InvalidSurfaceSize,
    TooFewPoints { min: usize },
    TooManyPoints { capacity: usize, actual: usize },
    PointOutOfRange,
    PointsNotRising,
    UnsupportedInterpolation,
    PointIndexOutOfRange { index: usize },
    InvalidZoomFactor,
}

impl fmt::Display for CurveEditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAxisRange { axis } => write!(f, "The curve's {axis} range must be finite and rising"),
            Self::InvalidAxisSnap { axis } => write!(f, "The curve's {axis} snap step must be positive"),
            Self::EmptyInterpolations => f.write_str("A curve needs at least one interpolation"),
            Self::ZeroMinPoints => f.write_str("A curve needs at least one point"),
            Self::InvalidSurfaceSize => f.write_str("A curve surface must have a positive size"),
            Self::TooFewPoints { min } => write!(f, "This curve needs at least {min} points"),
            Self::TooManyPoints { capacity, actual } => {
                write!(
                    f,
                    "The document offers {capacity} curve points but the curve holds {actual}"
                )
            }
            Self::PointOutOfRange => f.write_str("A curve point lies outside the curve's ranges"),
            Self::PointsNotRising => f.write_str("Curve points must rise in x"),
            Self::UnsupportedInterpolation => f.write_str("This curve does not offer that interpolation"),
            Self::PointIndexOutOfRange { index } => write!(f, "The curve has no point {index}"),
            Self::InvalidZoomFactor => f.write_str("A curve zoom factor must be positive"),
        }
    }
}

impl std::error::Error for CurveEditorError {}

/// How far apart, in pixels, the drawn line samples the domain.
const LINE_STEP: f32 = 2.0;

/// What one finished gesture did to a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveEditKind {
    Move,
    Insert,
    Delete,
    Interpolation,
}

impl CurveEditKind {
    /// The undo label of this edit.
    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Move Curve Point",
            Self::Insert => "Add Curve Point",
            Self::Delete => "Delete Curve Point",
            Self::Interpolation => "Change Curve Interpolation",
        }
    }
}

/// One finished gesture, for the domain to write as one undo entry.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveEdit<I> {
    pub kind: CurveEditKind,
    pub points: Vec<CurvePoint<I>>,
    pub previous: Vec<CurvePoint<I>>,
}

struct Drag<I> {
    kind: CurveEditKind,
    index: usize,
    anchor: [f32; 2],
    start: [f64; 2],
    previous: Vec<CurvePoint<I>>,
    previous_selection: Option<usize>,
}

/// One curve being edited: the points on screen, what is selected, the view,
/// and the gesture under way.
pub struct CurveEditor<D: CurveDomain> {
    pub(super) surface: CurveSurface,
    pub(super) domain: D,
    x: CurveAxis,
    y: CurveAxis,
    points: Vec<CurvePoint<D::Interpolation>>,
    selected: Option<usize>,
    view: CurveView,
    snapping: bool,
    drag: Option<Drag<D::Interpolation>>,
    pub(super) panning: bool,
    pub(super) presented: Option<super::present::Presented>,
    pub(super) mounted: Option<UiDocumentInstanceId>,
}

impl<D: CurveDomain> CurveEditor<D> {
    pub fn new(
        surface: CurveSurface,
        domain: D,
        points: Vec<CurvePoint<D::Interpolation>>,
    ) -> Result<Self, CurveEditorError> {
        let (x, y) = (domain.x_axis(), domain.y_axis());
        x.check("x")?;
        y.check("y")?;
        if domain.interpolations().is_empty() {
            return Err(CurveEditorError::EmptyInterpolations);
        }
        if domain.min_points() == 0 {
            return Err(CurveEditorError::ZeroMinPoints);
        }
        if !surface.size.iter().all(|side| side.is_finite() && *side > 0.0) {
            return Err(CurveEditorError::InvalidSurfaceSize);
        }
        let view = CurveView::whole(&x, &y, surface.size);
        let editor = Self {
            surface,
            domain,
            x,
            y,
            points: vec![],
            selected: None,
            view,
            snapping: true,
            drag: None,
            panning: false,
            presented: None,
            mounted: None,
        };
        editor.check(&points)?;
        Ok(Self { points, ..editor })
    }

    fn check(&self, points: &[CurvePoint<D::Interpolation>]) -> Result<(), CurveEditorError> {
        if points.len() < self.domain.min_points() {
            return Err(CurveEditorError::TooFewPoints {
                min: self.domain.min_points(),
            });
        }
        if points.len() > self.surface.capacity {
            return Err(CurveEditorError::TooManyPoints {
                capacity: self.surface.capacity,
                actual: points.len(),
            });
        }
        let inside =
            |axis: &CurveAxis, value: f64| value.is_finite() && (axis.range[0]..=axis.range[1]).contains(&value);
        if !points
            .iter()
            .all(|point| inside(&self.x, point.x) && inside(&self.y, point.y))
        {
            return Err(CurveEditorError::PointOutOfRange);
        }
        if !points.windows(2).all(|pair| pair[0].x < pair[1].x) {
            return Err(CurveEditorError::PointsNotRising);
        }
        if !points
            .iter()
            .all(|point| self.domain.interpolations().contains(&point.interpolation))
        {
            return Err(CurveEditorError::UnsupportedInterpolation);
        }
        Ok(())
    }

    pub fn domain(&self) -> &D {
        &self.domain
    }

    pub fn surface(&self) -> &CurveSurface {
        &self.surface
    }

    /// Whether dragged values land on the axes' grids.
    pub fn set_snapping(&mut self, snapping: bool) {
        self.snapping = snapping;
    }

    /// The points on screen, gesture preview included.
    pub fn points(&self) -> &[CurvePoint<D::Interpolation>] {
        &self.points
    }

    /// The points as the document holds them, without any gesture's preview.
    pub fn committed(&self) -> &[CurvePoint<D::Interpolation>] {
        self.drag.as_ref().map_or(&self.points, |drag| &drag.previous)
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn view(&self) -> &CurveView {
        &self.view
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The curve the document holds now, after an undo or an outside change.
    /// A gesture under way ended with what it was editing.
    pub fn set_points(&mut self, points: Vec<CurvePoint<D::Interpolation>>) -> Result<(), CurveEditorError> {
        self.check(&points)?;
        self.drag = None;
        self.points = points;
        self.selected = self.selected.filter(|index| *index < self.points.len());
        Ok(())
    }

    pub fn select(&mut self, index: Option<usize>) -> Result<(), CurveEditorError> {
        if let Some(index) = index
            && index >= self.points.len()
        {
            return Err(CurveEditorError::PointIndexOutOfRange { index });
        }
        self.selected = index;
        Ok(())
    }

    /// Whether another point fits in the document's pool.
    pub fn can_insert(&self) -> bool {
        self.points.len() < self.surface.capacity
    }

    /// Begin dragging a point: `at` is the pointer in window units. Only its
    /// travel from here counts, so the grab offset never moves the value.
    pub fn press_point(&mut self, index: usize, at: [f32; 2]) -> bool {
        if self.drag.is_some() || index >= self.points.len() {
            return false;
        }
        let previous_selection = self.selected;
        self.selected = Some(index);
        self.begin(CurveEditKind::Move, index, at, self.points.clone(), previous_selection);
        true
    }

    /// Insert a point in the middle of the span after `index`, on the curve as
    /// it stands, and begin dragging it.
    pub fn press_insert(&mut self, index: usize, at: [f32; 2]) -> bool {
        if self.drag.is_some() || !self.can_insert() || index + 1 >= self.points.len() {
            return false;
        }
        let previous = self.points.clone();
        let previous_selection = self.selected;
        let x = (self.points[index].x + self.points[index + 1].x) / 2.0;
        let y = self.domain.sample(&self.points, x);
        let inserted = CurvePoint::new(
            x,
            y.clamp(self.y.range[0], self.y.range[1]),
            self.points[index].interpolation,
        );
        self.points.insert(index + 1, inserted);
        self.selected = Some(index + 1);
        self.begin(CurveEditKind::Insert, index + 1, at, previous, previous_selection);
        true
    }

    fn begin(
        &mut self,
        kind: CurveEditKind,
        index: usize,
        anchor: [f32; 2],
        previous: Vec<CurvePoint<D::Interpolation>>,
        previous_selection: Option<usize>,
    ) {
        let point = self.points[index];
        self.drag = Some(Drag {
            kind,
            index,
            anchor,
            start: [point.x, point.y],
            previous,
            previous_selection,
        });
    }

    /// Preview the dragged point for a pointer at `at`. An axis the pointer has
    /// not traveled along keeps its value exactly, so a press that does not move
    /// changes nothing even when the point lies off the grid.
    pub fn drag_to(&mut self, at: [f32; 2]) -> bool {
        let Some(drag) = &self.drag else {
            return false;
        };
        let (index, [start_x, start_y]) = (drag.index, drag.start);
        let [travel_x, travel_y] = [at[0] - drag.anchor[0], at[1] - drag.anchor[1]];
        let [scale_x, scale_y] = self.view.scale();
        let x = if travel_x == 0.0 {
            start_x
        } else {
            let x = start_x + f64::from(travel_x) / scale_x;
            self.neighbor_clamped(index, self.land(&self.x, x))
        };
        let y = if travel_y == 0.0 {
            start_y
        } else {
            self.land(&self.y, start_y - f64::from(travel_y) / scale_y)
        };
        let point = &mut self.points[index];
        let changed = point.x != x || point.y != y;
        point.x = x;
        point.y = y;
        changed
    }

    fn land(&self, axis: &CurveAxis, value: f64) -> f64 {
        if self.snapping {
            axis.snapped(value)
        } else {
            axis.clamped(value)
        }
    }

    /// A point keeps its place between its neighbors, a whole snap step or a
    /// sliver of the range away from each.
    fn neighbor_clamped(&self, index: usize, x: f64) -> f64 {
        let grid = self.x.snap.filter(|_| self.snapping);
        let gap = grid.unwrap_or(self.x.span() * 1e-6);
        let low = index
            .checked_sub(1)
            .map_or(self.x.range[0], |before| self.points[before].x + gap);
        let high = self
            .points
            .get(index + 1)
            .map_or(self.x.range[1], |after| after.x - gap);
        if low > high {
            return self.points[index].x;
        }
        x.clamp(low, high)
    }

    /// End the gesture. An edit comes back once, and only when the curve is
    /// different from where the gesture began.
    pub fn release(&mut self) -> Option<CurveEdit<D::Interpolation>> {
        let drag = self.drag.take()?;
        (drag.previous != self.points).then(|| CurveEdit {
            kind: drag.kind,
            points: self.points.clone(),
            previous: drag.previous,
        })
    }

    /// Abandon the gesture, restoring the curve and selection it began on.
    pub fn cancel(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        self.points = drag.previous;
        self.selected = drag.previous_selection;
        true
    }

    /// Delete the selected point, unless a gesture holds the curve or the
    /// domain's floor stops it.
    pub fn delete_selected(&mut self) -> Option<CurveEdit<D::Interpolation>> {
        let index = self.selected.filter(|_| self.drag.is_none())?;
        if self.points.len() <= self.domain.min_points() {
            return None;
        }
        let previous = self.points.clone();
        self.points.remove(index);
        self.selected = Some(index.min(self.points.len() - 1));
        Some(CurveEdit {
            kind: CurveEditKind::Delete,
            points: self.points.clone(),
            previous,
        })
    }

    /// Give the selected point an interpolation the domain offers. An edit
    /// comes back only when that changes anything.
    pub fn set_interpolation(
        &mut self,
        interpolation: D::Interpolation,
    ) -> Result<Option<CurveEdit<D::Interpolation>>, CurveEditorError> {
        if !self.domain.interpolations().contains(&interpolation) {
            return Err(CurveEditorError::UnsupportedInterpolation);
        }
        let Some(index) = self.selected.filter(|_| self.drag.is_none()) else {
            return Ok(None);
        };
        let previous = self.points.clone();
        self.domain.set_interpolation(&mut self.points, index, interpolation);
        Ok((previous != self.points).then(|| CurveEdit {
            kind: CurveEditKind::Interpolation,
            points: self.points.clone(),
            previous,
        }))
    }

    /// Scale the view around its center. Values stay what they are.
    pub fn zoom(&mut self, factor: f64) -> Result<(), CurveEditorError> {
        if !factor.is_finite() || factor <= 0.0 {
            return Err(CurveEditorError::InvalidZoomFactor);
        }
        self.view.zoom(factor, &self.x, &self.y);
        Ok(())
    }

    /// Slide the view by a pixel distance. Values stay what they are.
    pub fn pan(&mut self, pixels: [f32; 2]) {
        self.view.pan(pixels, &self.x, &self.y);
    }

    /// The domain's value at `x` on the curve on screen.
    pub fn sample(&self, x: f64) -> f64 {
        self.domain.sample(&self.points, x)
    }

    /// The `d` of the line: the domain sampled across the surface, and at each
    /// point in view so a key is never cut off between two columns.
    pub fn line_path(&self) -> String {
        let ([low, high], _) = self.view.visible();
        let columns = (self.surface.size[0] / LINE_STEP).ceil() as usize;
        let mut positions: Vec<f64> = (0..=columns)
            .map(|column| low + (high - low) * column as f64 / columns as f64)
            .chain(
                self.points
                    .iter()
                    .map(|point| point.x)
                    .filter(|x| (low..=high).contains(x)),
            )
            .collect();
        positions.sort_by(f64::total_cmp);
        positions.dedup();
        let mut path = String::with_capacity(positions.len() * 16);
        for (at, x) in positions.into_iter().enumerate() {
            let [px, py] = self.view.to_pixel(x, self.sample(x));
            let verb = if at == 0 { 'M' } else { 'L' };
            let _ = write!(path, "{verb} {px:.2} {py:.2} ");
        }
        path.truncate(path.trim_end().len());
        path
    }

    /// The pixel each point's handle centers on, when it has one. The point being
    /// dragged always does: its handle holds the pointer, wherever it has gone.
    pub(super) fn point_handles(&self) -> Vec<Option<[f32; 2]>> {
        let dragged = self.drag.as_ref().map(|drag| drag.index);
        self.points
            .iter()
            .enumerate()
            .map(|(index, point)| {
                (dragged == Some(index) || self.view.contains(point.x, point.y))
                    .then(|| self.view.to_pixel(point.x, point.y))
            })
            .collect()
    }

    /// The pixel each span's insert handle centers on, when another point fits.
    /// `None` during a gesture, whose handle holds the pointer and stays put.
    pub(super) fn insert_handles(&self) -> Option<Vec<Option<[f32; 2]>>> {
        if self.drag.is_some() {
            return None;
        }
        if !self.can_insert() {
            return Some(vec![]);
        }
        Some(
            self.points
                .windows(2)
                .map(|pair| {
                    let x = (pair[0].x + pair[1].x) / 2.0;
                    let y = self.sample(x);
                    self.view.contains(x, y).then(|| self.view.to_pixel(x, y))
                })
                .collect(),
        )
    }

    /// What the selected point holds, in the domain's units.
    pub fn readout(&self) -> String {
        self.selected
            .and_then(|index| self.points.get(index))
            .map_or_else(String::new, |point| {
                format!("{:.3} {}, {:.3} {}", point.x, self.x.unit, point.y, self.y.unit)
            })
    }
}
