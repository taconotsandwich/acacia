//! The geometry the spatial containers share between 2D and 3D.
//!
//! The octree behind the spatial map and the k-d tree each run one
//! algorithm that does not depend on the dimension. [`Space`] names the
//! point and bounds types of a dimension and the few operations those
//! algorithms need, so each algorithm is written once and a public container
//! wraps it with its own types.

use acacia_core::Aabb3D;
use glam::Vec3;

/// A dimension the spatial trees partition.
pub(crate) trait Space {
    /// A position.
    type Point: Copy;
    /// An axis-aligned box.
    type Bounds: Copy;

    /// How many axes a point has.
    const AXES: usize;
    /// How many children a region tree node splits into: one per corner.
    const CHILDREN: usize = 1 << Self::AXES;

    /// The point whose coordinate on each axis `coordinate` returns.
    fn point(coordinate: impl FnMut(usize) -> f32) -> Self::Point;
    /// The coordinate of `point` on `axis`.
    fn coordinate(point: Self::Point, axis: usize) -> f32;
    /// The squared distance between two points.
    fn distance_sq(a: Self::Point, b: Self::Point) -> f32;

    /// The box spanning `min` to `max`.
    fn bounds(min: Self::Point, max: Self::Point) -> Self::Bounds;
    /// The lowest corner of `bounds`.
    fn min(bounds: &Self::Bounds) -> Self::Point;
    /// The highest corner of `bounds`.
    fn max(bounds: &Self::Bounds) -> Self::Point;
    /// The centre of `bounds`.
    fn center(bounds: &Self::Bounds) -> Self::Point;
}

/// Three dimensions: `Vec3` points and `Aabb3D` bounds.
pub(crate) struct Space3D;

impl Space for Space3D {
    type Point = Vec3;
    type Bounds = Aabb3D;

    const AXES: usize = 3;

    fn point(mut coordinate: impl FnMut(usize) -> f32) -> Vec3 {
        Vec3::new(coordinate(0), coordinate(1), coordinate(2))
    }

    fn coordinate(point: Vec3, axis: usize) -> f32 {
        point[axis]
    }

    fn distance_sq(a: Vec3, b: Vec3) -> f32 {
        a.distance_squared(b)
    }

    fn bounds(min: Vec3, max: Vec3) -> Aabb3D {
        Aabb3D::from_min_max(min, max)
    }

    fn min(bounds: &Aabb3D) -> Vec3 {
        bounds.min
    }

    fn max(bounds: &Aabb3D) -> Vec3 {
        bounds.max
    }

    fn center(bounds: &Aabb3D) -> Vec3 {
        bounds.center()
    }
}
