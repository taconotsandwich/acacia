//! The 3D spline.

use alloc::vec::Vec;

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Quaternion, Vector3};
use glam::{Mat3, Quat};

use crate::error::SplineError;
use crate::path::{MAX_SPLINE_POINTS, Path, direction, locate};
use crate::point::SplinePoint3D;
use crate::spline2d::check_points;

/// A 3D spline: cubic Bezier segments through its points, open or closed, with a roll at
/// each point that turns its up direction about the curve.
///
/// It is also the component a node carries to hold a path that other components follow;
/// its points are in the node's local space. Sampling by fraction and by distance is
/// described in the [crate documentation](crate).
#[derive(Debug, Clone, PartialEq, Default, acacia_ecs::Component)]
pub struct Spline3D {
    points: Vec<SplinePoint3D>,
    closed: bool,
}

/// The nearest place on a [`Spline3D`] to a position.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplineNearest3D {
    /// Where it is along the spline, as a fraction.
    pub fraction: f32,
    pub position: Vector3,
    /// How far it is from the position asked about.
    pub distance: f32,
}

impl Spline3D {
    /// This spline through `points`, refused when a value is not finite or there are more
    /// than [`MAX_SPLINE_POINTS`](crate::engine::MAX_SPLINE_POINTS).
    pub fn with_points(mut self, points: Vec<SplinePoint3D>) -> Result<Self, SplineError> {
        check_points(&points)?;
        self.points = points;
        Ok(self)
    }

    /// This spline, joined from its last point back to its first when `closed`.
    pub fn with_closed(mut self, closed: bool) -> Self {
        self.closed = closed;
        self
    }

    pub fn points(&self) -> &[SplinePoint3D] {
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
    pub fn position_at(&self, fraction: f32) -> Vector3 {
        self.position(locate(self.points.len(), self.closed, fraction))
    }

    /// The unit direction of travel at `fraction`, zero where the spline does not move.
    pub fn tangent_at(&self, fraction: f32) -> Vector3 {
        self.tangent(locate(self.points.len(), self.closed, fraction))
    }

    /// The orientation at `fraction`: +Z along [`Self::tangent_at`], +Y as near world up
    /// as the tangent allows (world +X when the tangent runs up or down), then turned
    /// about the tangent by the roll blended between the segment's points.
    pub fn rotation_at(&self, fraction: f32) -> Quaternion {
        self.rotation(locate(self.points.len(), self.closed, fraction))
    }

    /// The position `distance` along the curve.
    pub fn position_at_distance(&self, distance: f32) -> Vector3 {
        self.position(self.path().locate_distance(distance))
    }

    /// The unit direction of travel `distance` along the curve.
    pub fn tangent_at_distance(&self, distance: f32) -> Vector3 {
        self.tangent(self.path().locate_distance(distance))
    }

    /// The orientation `distance` along the curve, as [`Self::rotation_at`] gives it.
    pub fn rotation_at_distance(&self, distance: f32) -> Quaternion {
        self.rotation(self.path().locate_distance(distance))
    }

    /// The nearest place on the curve to `position`, or `None` without a segment.
    pub fn closest_point(&self, position: Vector3) -> Option<SplineNearest3D> {
        let path = self.path();
        path.nearest(position).map(|nearest| SplineNearest3D {
            fraction: path.fraction(nearest.segment, nearest.u),
            position: nearest.position,
            distance: nearest.distance,
        })
    }

    /// This spline with a point inserted at `fraction` that leaves the curve's shape as it
    /// was, or `None` without a segment or when the spline holds
    /// [`MAX_SPLINE_POINTS`](crate::engine::MAX_SPLINE_POINTS).
    ///
    /// The new point follows the point its segment starts at and takes the roll blended
    /// between them. A straight segment between two linear points takes a linear point;
    /// any other segment takes a continuous point and shortens the handles beside it.
    pub fn split(&self, fraction: f32) -> Option<Self> {
        let (segment, u) = locate(self.points.len(), self.closed, fraction)?;
        (self.points.len() < MAX_SPLINE_POINTS).then(|| Self {
            points: self.path().split(segment, u),
            closed: self.closed,
        })
    }

    fn path(&self) -> Path<'_, SplinePoint3D> {
        Path::new(&self.points, self.closed)
    }

    fn position(&self, at: Option<(usize, f32)>) -> Vector3 {
        match at {
            Some((segment, u)) => self.path().segment(segment).value(u),
            None => self.points.first().map_or(Vector3::ZERO, |point| point.position),
        }
    }

    fn tangent(&self, at: Option<(usize, f32)>) -> Vector3 {
        at.map_or(Vector3::ZERO, |(segment, u)| {
            direction(&self.path().segment(segment), u)
        })
    }

    fn rotation(&self, at: Option<(usize, f32)>) -> Quaternion {
        let Some((segment, u)) = at else {
            return self.points.first().map_or(Quaternion::IDENTITY, |point| {
                Quaternion::create_from_axis_angle(Vector3::UNIT_Z, point.roll)
            });
        };
        let path = self.path();
        let (start, end) = (&self.points[segment], &self.points[path.end_of(segment)]);
        let roll = start.roll + (end.roll - start.roll) * u;
        orientation(direction(&path.segment(segment), u), roll)
    }
}

#[cfg(feature = "native-scripts")]
impl Spline3D {
    /// A copy of the `Spline3D` component `entity` carries, or `None` when the node is dead or
    /// carries none. The twin of C# `Spline3D.Of`, which copies the component too: editing the
    /// copy leaves the node's spline as it was.
    ///
    /// A declared script reads the component, so it declares `read` for [`Spline3D`].
    pub fn of(ctx: &acacia_script_host::ctx::ScriptCtx<'_>, entity: acacia_ecs::Entity) -> Option<Self> {
        ctx.get_on::<Self>(entity).map(|spline| Self::clone(&spline))
    }
}

/// The rotation whose +Z is `forward` and whose +Y is as near world up as `forward`
/// allows, turned `roll` radians about `forward`. A zero `forward` keeps +Z.
fn orientation(forward: Vector3, roll: f32) -> Quaternion {
    if forward == Vector3::ZERO {
        return Quaternion::create_from_axis_angle(Vector3::UNIT_Z, roll);
    }
    let up = if forward.dot(Vector3::UNIT_Y).abs() > 0.999 {
        Vector3::UNIT_X
    } else {
        Vector3::UNIT_Y
    };
    let right = up.cross(forward).normalize();
    let up = forward.cross(right);
    Quaternion::create_from_axis_angle(forward, roll)
        * Quat::from_mat3(&Mat3::from_cols(right.to_glam(), up.to_glam(), forward.to_glam())).to_script()
}
