//! The geometry the spatial containers share between 2D and 3D.
//!
//! The quadtree and octree behind the spatial maps, and the k-d trees, run
//! one algorithm in either dimension. [`Space`] names the point and bounds
//! types of a dimension and the few operations those algorithms need, so
//! each algorithm is written once and the public 2D and 3D containers wrap
//! it with their own types.

use acacia_core::engine::ToGlam;
use acacia_core::{Aabb3D, Rect};
use glam::{Vec2, Vec3};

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

/// Two dimensions: `Vec2` points and `Rect` bounds.
pub(crate) struct Space2D;

/// Three dimensions: `Vec3` points and `Aabb3D` bounds.
pub(crate) struct Space3D;

impl Space for Space2D {
    type Point = Vec2;
    type Bounds = Rect;

    const AXES: usize = 2;

    fn point(mut coordinate: impl FnMut(usize) -> f32) -> Vec2 {
        Vec2::new(coordinate(0), coordinate(1))
    }

    fn coordinate(point: Vec2, axis: usize) -> f32 {
        point[axis]
    }

    fn distance_sq(a: Vec2, b: Vec2) -> f32 {
        a.distance_squared(b)
    }

    fn bounds(min: Vec2, max: Vec2) -> Rect {
        acacia_core::engine::rect_between(min, max)
    }

    fn min(bounds: &Rect) -> Vec2 {
        bounds.min().to_glam()
    }

    fn max(bounds: &Rect) -> Vec2 {
        bounds.max().to_glam()
    }

    fn center(bounds: &Rect) -> Vec2 {
        bounds.center().to_glam()
    }
}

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
        acacia_core::engine::aabb3d(min, max)
    }

    fn min(bounds: &Aabb3D) -> Vec3 {
        bounds.min().to_glam()
    }

    fn max(bounds: &Aabb3D) -> Vec3 {
        bounds.max().to_glam()
    }

    fn center(bounds: &Aabb3D) -> Vec3 {
        bounds.center().to_glam()
    }
}
