//! Moving between two transforms by what they do rather than by their
//! numbers.
//!
//! Halfway between a box turned a quarter and one not turned at all is a box
//! turned an eighth, which no blend of the two matrices' entries gives: their
//! average shrinks the box as it turns. So each matrix is taken apart into the
//! moves CSS composes it from -- a translation, a turn, a skew and a scale,
//! and in 3D a perspective -- the moves are blended, and the result is put
//! back together. Two matrices that keep to the plane are taken apart as CSS
//! Transforms 1 states and turn through an angle; any other pair is taken
//! apart as CSS Transforms 2 states and turns through a quaternion.

use std::f32::consts::{PI, TAU};

use super::{Transform, projective};

impl Transform {
    /// The transform `progress` of the way from this one to `to`, or `None`
    /// when either has collapsed space so far that it has no moves to take
    /// apart, which is where CSS steps from one to the other instead.
    pub fn interpolate(self, to: Self, progress: f32) -> Option<Self> {
        match (self.affine(), to.affine()) {
            (Some(from), Some(to)) => {
                Some(Planar::of(from).toward(Planar::of(to), progress).compose())
            }
            _ => Some(
                Spatial::of(self)?
                    .toward(Spatial::of(to)?, progress)
                    .compose(),
            ),
        }
    }
}

fn lerp(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

fn lerp_each<const N: usize>(from: [f32; N], to: [f32; N], progress: f32) -> [f32; N] {
    std::array::from_fn(|index| lerp(from[index], to[index], progress))
}

/// A 2D affine map taken apart: `translate * rotate(angle) * residual *
/// scale`, where the residual is whatever skew is left once the scale and the
/// turn are out.
#[derive(Clone, Copy)]
struct Planar {
    translate: [f32; 2],
    scale: [f32; 2],
    angle: f32,
    /// The residual's two columns.
    residual: [f32; 4],
}

impl Planar {
    fn of([a, b, c, d, tx, ty]: [f32; 6]) -> Self {
        let mut scale = [a.hypot(b), c.hypot(d)];
        // A map that mirrors has one axis flipped, and which one is a choice:
        // CSS flips the one whose unit vector lies further from its own axis.
        if a * d - b * c < 0.0 {
            if a < d {
                scale[0] = -scale[0];
            } else {
                scale[1] = -scale[1];
            }
        }
        let unit = |column: [f32; 2], scale: f32| {
            if scale == 0.0 {
                column
            } else {
                column.map(|value| value / scale)
            }
        };
        let x = unit([a, b], scale[0]);
        let y = unit([c, d], scale[1]);
        let angle = x[1].atan2(x[0]);
        // The residual is what is left once the turn is undone.
        let (sin, cos) = angle.sin_cos();
        let undo = |[u, v]: [f32; 2]| [cos * u + sin * v, -sin * u + cos * v];
        let [r0, r1] = undo(x);
        let [r2, r3] = undo(y);
        Self {
            translate: [tx, ty],
            scale,
            angle,
            residual: [r0, r1, r2, r3],
        }
    }

    fn toward(self, to: Self, progress: f32) -> Self {
        let (mut from, mut to) = (self, to);
        // An x flipped one way and a y flipped the other are both a half turn
        // with no flip at all, which is the one to turn through.
        if (from.scale[0] < 0.0 && to.scale[1] < 0.0) || (from.scale[1] < 0.0 && to.scale[0] < 0.0)
        {
            from.scale = from.scale.map(|value| -value);
            from.angle += if from.angle < 0.0 { PI } else { -PI };
        }
        // Never the long way round.
        if from.angle == 0.0 {
            from.angle = TAU;
        }
        if to.angle == 0.0 {
            to.angle = TAU;
        }
        if (from.angle - to.angle).abs() > PI {
            if from.angle > to.angle {
                from.angle -= TAU;
            } else {
                to.angle -= TAU;
            }
        }
        Self {
            translate: lerp_each(from.translate, to.translate, progress),
            scale: lerp_each(from.scale, to.scale, progress),
            angle: lerp(from.angle, to.angle, progress),
            residual: lerp_each(from.residual, to.residual, progress),
        }
    }

    fn compose(self) -> Transform {
        let [r0, r1, r2, r3] = self.residual;
        Transform::scaling(self.scale[0], self.scale[1])
            .then(Transform::from_affine([r0, r1, r2, r3, 0.0, 0.0]))
            .then(Transform::rotation(self.angle))
            .then(Transform::translation(self.translate[0], self.translate[1]))
    }
}

/// A 4x4 matrix taken apart: `perspective * translate * rotate * skew *
/// scale`, with the turn as a unit quaternion `[x, y, z, w]`.
#[derive(Clone, Copy)]
struct Spatial {
    perspective: [f32; 4],
    translate: [f32; 3],
    quaternion: [f32; 4],
    /// The xy, xz and yz shears.
    skew: [f32; 3],
    scale: [f32; 3],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a` with `amount` of `b` taken off it.
fn minus(a: [f32; 3], b: [f32; 3], amount: f32) -> [f32; 3] {
    [
        a[0] - b[0] * amount,
        a[1] - b[1] * amount,
        a[2] - b[2] * amount,
    ]
}

impl Spatial {
    fn of(transform: Transform) -> Option<Self> {
        let mut m = transform.matrix();
        if m[15] == 0.0 {
            return None;
        }
        let w = m[15];
        m = m.map(|value| value / w);
        // The matrix with its perspective row cleared is the affine part, and
        // undoing it from the perspective row leaves the perspective alone.
        // Its inverse also says whether the matrix has collapsed.
        let mut affine = m;
        affine[3] = 0.0;
        affine[7] = 0.0;
        affine[11] = 0.0;
        affine[15] = 1.0;
        let undo = projective::inverse(&affine)?;
        let perspective = if m[3] != 0.0 || m[7] != 0.0 || m[11] != 0.0 {
            let row = [m[3], m[7], m[11], m[15]];
            std::array::from_fn(|column| (0..4).map(|k| row[k] * undo[column * 4 + k]).sum())
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };

        // Gram-Schmidt over the linear part's columns: each column's length
        // is a scale, and how far it leans on the ones before it a shear.
        let mut axes = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
        let mut scale = [0.0; 3];
        let mut skew = [0.0; 3];
        let normalize = |axis: [f32; 3]| {
            let length = dot(axis, axis).sqrt();
            (length, axis.map(|value| value / length))
        };
        (scale[0], axes[0]) = normalize(axes[0]);
        skew[0] = dot(axes[0], axes[1]);
        axes[1] = minus(axes[1], axes[0], skew[0]);
        (scale[1], axes[1]) = normalize(axes[1]);
        skew[0] /= scale[1];
        skew[1] = dot(axes[0], axes[2]);
        axes[2] = minus(axes[2], axes[0], skew[1]);
        skew[2] = dot(axes[1], axes[2]);
        axes[2] = minus(axes[2], axes[1], skew[2]);
        (scale[2], axes[2]) = normalize(axes[2]);
        skew[1] /= scale[2];
        skew[2] /= scale[2];
        // A mirrored basis is a turn with every scale negated.
        if dot(axes[0], cross(axes[1], axes[2])) < 0.0 {
            scale = scale.map(|value| -value);
            axes = axes.map(|axis| axis.map(|value| -value));
        }

        Some(Self {
            perspective,
            translate: [m[12], m[13], m[14]],
            quaternion: quaternion(axes),
            skew,
            scale,
        })
    }

    fn toward(self, to: Self, progress: f32) -> Self {
        Self {
            perspective: lerp_each(self.perspective, to.perspective, progress),
            translate: lerp_each(self.translate, to.translate, progress),
            quaternion: slerp(self.quaternion, to.quaternion, progress),
            skew: lerp_each(self.skew, to.skew, progress),
            scale: lerp_each(self.scale, to.scale, progress),
        }
    }

    fn compose(self) -> Transform {
        let [x, y, z, w] = self.quaternion;
        let rotation = Transform::from_matrix([
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
            0.0,
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
            0.0,
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ]);
        let [xy, xz, yz] = self.skew;
        let mut skew = Transform::IDENTITY.matrix();
        skew[4] = xy;
        skew[8] = xz;
        skew[9] = yz;
        let mut perspective = Transform::IDENTITY.matrix();
        for (row, value) in self.perspective.into_iter().enumerate() {
            perspective[row * 4 + 3] = value;
        }
        let [tx, ty, tz] = self.translate;
        let [sx, sy, sz] = self.scale;
        Transform::scaling_3d(sx, sy, sz)
            .then(Transform::from_matrix(skew))
            .then(rotation)
            .then(Transform::translation_3d(tx, ty, tz))
            .then(Transform::from_matrix(perspective))
    }
}

/// The unit quaternion of the turn whose columns are `axes`, with its real
/// part never negative, the one CSS Transforms 2 takes out.
///
/// CSS takes each component's size from its own square root and its sign from
/// the matrix, which is exact in real numbers and not in single precision: a
/// component near zero is the root of a difference rounding has already
/// spoiled. So the largest component is taken from its root, where rounding
/// does not matter, and the other three from sums and differences of the
/// matrix's off-diagonal entries divided by it.
fn quaternion(axes: [[f32; 3]; 3]) -> [f32; 4] {
    let at = |row: usize, column: usize| axes[column][row];
    let (m00, m11, m22) = (at(0, 0), at(1, 1), at(2, 2));
    let trace = m00 + m11 + m22;
    let quaternion = if trace > 0.0 {
        let s = 2.0 * (1.0 + trace).sqrt();
        [
            (at(2, 1) - at(1, 2)) / s,
            (at(0, 2) - at(2, 0)) / s,
            (at(1, 0) - at(0, 1)) / s,
            0.25 * s,
        ]
    } else if m00 > m11 && m00 > m22 {
        let s = 2.0 * (1.0 + m00 - m11 - m22).sqrt();
        [
            0.25 * s,
            (at(0, 1) + at(1, 0)) / s,
            (at(0, 2) + at(2, 0)) / s,
            (at(2, 1) - at(1, 2)) / s,
        ]
    } else if m11 > m22 {
        let s = 2.0 * (1.0 + m11 - m00 - m22).sqrt();
        [
            (at(0, 1) + at(1, 0)) / s,
            0.25 * s,
            (at(1, 2) + at(2, 1)) / s,
            (at(0, 2) - at(2, 0)) / s,
        ]
    } else {
        let s = 2.0 * (1.0 + m22 - m00 - m11).sqrt();
        [
            (at(0, 2) + at(2, 0)) / s,
            (at(1, 2) + at(2, 1)) / s,
            0.25 * s,
            (at(1, 0) - at(0, 1)) / s,
        ]
    };
    if quaternion[3] < 0.0 {
        quaternion.map(|component| -component)
    } else {
        quaternion
    }
}

/// The unit quaternion `progress` of the way along the great arc from `from`
/// to `to`, as CSS Transforms 2 states it: the arc the two quaternions span,
/// with neither negated to pick the shorter one.
fn slerp(from: [f32; 4], to: [f32; 4], progress: f32) -> [f32; 4] {
    let product = (0..4)
        .map(|index| from[index] * to[index])
        .sum::<f32>()
        .clamp(-1.0, 1.0);
    if product.abs() == 1.0 {
        return from;
    }
    let theta = product.acos();
    let weight = (progress * theta).sin() / (1.0 - product * product).sqrt();
    let keep = (progress * theta).cos() - product * weight;
    std::array::from_fn(|index| from[index] * keep + to[index] * weight)
}

#[cfg(test)]
#[path = "../tests/transform/interpolate.rs"]
mod tests;
