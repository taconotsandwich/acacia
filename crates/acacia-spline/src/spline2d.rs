//! The 2D spline.

use alloc::vec::Vec;

use acacia_core::Vector2;
use acacia_curve::engine::CubicSegment;

use crate::error::SplineError;
use crate::path::{Knot, MAX_SPLINE_POINTS, Path, direction, locate};
use crate::point::SplinePoint2D;

/// A 2D spline: cubic Bezier segments through its points, open or closed.
///
/// It is also the component a node carries to hold a path that other components follow;
/// its points are in the node's local space. Sampling by fraction and by distance is
/// described in the [crate documentation](crate).
#[derive(Debug, Clone, PartialEq, Default, acacia_ecs::Component)]
pub struct Spline2D {
    points: Vec<SplinePoint2D>,
    closed: bool,
}

/// The nearest place on a [`Spline2D`] to a position.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplineNearest2D {
    /// Where it is along the spline, as a fraction.
    pub fraction: f32,
    pub position: Vector2,
    /// How far it is from the position asked about.
    pub distance: f32,
}

impl Spline2D {
    /// This spline through `points`, refused when a value is not finite or there are more
    /// than [`MAX_SPLINE_POINTS`](crate::engine::MAX_SPLINE_POINTS).
    pub fn with_points(mut self, points: Vec<SplinePoint2D>) -> Result<Self, SplineError> {
        check_points(&points)?;
        self.points = points;
        Ok(self)
    }

    /// This spline, joined from its last point back to its first when `closed`.
    pub fn with_closed(mut self, closed: bool) -> Self {
        self.closed = closed;
        self
    }

    pub fn points(&self) -> &[SplinePoint2D] {
        &self.points
    }

    /// Whether a segment joins the last point back to the first.
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// How many segments the points form: none below two points.
    pub fn segment_count(&self) -> usize {
        self.path().segment_count()
    }

    /// The length of the curve.
    pub fn length(&self) -> f32 {
        self.path().length()
    }

    /// The position at `fraction`. A spline without a segment holds its one point, or the
    /// origin.
    pub fn position_at(&self, fraction: f32) -> Vector2 {
        self.position(locate(self.points.len(), self.closed, fraction))
    }

    /// The unit direction of travel at `fraction`, zero where the spline does not move.
    pub fn tangent_at(&self, fraction: f32) -> Vector2 {
        self.tangent(locate(self.points.len(), self.closed, fraction))
    }

    /// The angle of [`Self::tangent_at`] from the +X axis, counterclockwise, in radians.
    pub fn rotation_at(&self, fraction: f32) -> f32 {
        angle(self.tangent_at(fraction))
    }

    /// The position `distance` along the curve.
    pub fn position_at_distance(&self, distance: f32) -> Vector2 {
        self.position(self.path().locate_distance(distance))
    }

    /// The unit direction of travel `distance` along the curve.
    pub fn tangent_at_distance(&self, distance: f32) -> Vector2 {
        self.tangent(self.path().locate_distance(distance))
    }

    /// The angle of [`Self::tangent_at_distance`] from the +X axis, in radians.
    pub fn rotation_at_distance(&self, distance: f32) -> f32 {
        angle(self.tangent_at_distance(distance))
    }

    /// The nearest place on the curve to `position`, or `None` without a segment.
    pub fn closest_point(&self, position: Vector2) -> Option<SplineNearest2D> {
        let path = self.path();
        path.nearest(position).map(|nearest| SplineNearest2D {
            fraction: path.fraction(nearest.segment, nearest.u),
            position: nearest.position,
            distance: nearest.distance,
        })
    }

    /// This spline with a point inserted at `fraction` that leaves the curve's shape as it
    /// was, or `None` without a segment or when the spline holds
    /// [`MAX_SPLINE_POINTS`](crate::engine::MAX_SPLINE_POINTS).
    ///
    /// The new point follows the point its segment starts at. A straight segment between
    /// two linear points takes a linear point; any other segment takes a continuous point
    /// and shortens the handles beside it.
    pub fn split(&self, fraction: f32) -> Option<Self> {
        let (segment, u) = locate(self.points.len(), self.closed, fraction)?;
        (self.points.len() < MAX_SPLINE_POINTS).then(|| Self {
            points: self.path().split(segment, u),
            closed: self.closed,
        })
    }

    /// The Bezier segment `segment` runs along, or `None` past the segments.
    pub(crate) fn segment_internal(&self, segment: usize) -> Option<CubicSegment<Vector2>> {
        (segment < self.segment_count()).then(|| self.path().segment(segment))
    }

    fn path(&self) -> Path<'_, SplinePoint2D> {
        Path::new(&self.points, self.closed)
    }

    fn position(&self, at: Option<(usize, f32)>) -> Vector2 {
        match at {
            Some((segment, u)) => self.path().segment(segment).value(u),
            None => self.points.first().map_or(Vector2::ZERO, |point| point.position),
        }
    }

    fn tangent(&self, at: Option<(usize, f32)>) -> Vector2 {
        at.map_or(Vector2::ZERO, |(segment, u)| {
            direction(&self.path().segment(segment), u)
        })
    }
}

#[cfg(feature = "native-scripts")]
impl Spline2D {
    /// A copy of the `Spline2D` component `entity` carries, or `None` when the node is dead or
    /// carries none. The twin of C# `Spline2D.Of`, which copies the component too: editing the
    /// copy leaves the node's spline as it was.
    ///
    /// A declared script reads the component, so it declares `read` for [`Spline2D`].
    pub fn of(ctx: &acacia_script_host::ctx::ScriptCtx<'_>, entity: acacia_ecs::Entity) -> Option<Self> {
        ctx.get_on::<Self>(entity).map(|spline| Self::clone(&spline))
    }
}

fn angle(direction: Vector2) -> f32 {
    if direction == Vector2::ZERO {
        0.0
    } else {
        libm::atan2f(direction.y, direction.x)
    }
}

/// Refuses points a spline cannot hold: non-finite values, or too many of them.
pub(crate) fn check_points<K: Knot>(points: &[K]) -> Result<(), SplineError> {
    if points.len() > MAX_SPLINE_POINTS {
        return Err(SplineError::TooManyPoints);
    }
    if !points.iter().all(Knot::is_finite) {
        return Err(SplineError::NonFinitePoint);
    }
    Ok(())
}
