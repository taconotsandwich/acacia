//! The part of [`Transform`] that leaves the plane: depth, turns about axes
//! in the plane, perspective, and what a projected box covers and faces.
//!
//! A box is flat, so every point of it is `(x, y, 0, 1)`. A matrix that tilts
//! it gives that point a depth and, through a perspective, a `w` other than
//! one; the point lands at `(X / W, Y / W)`, and only where `W` is positive is
//! it in front of the eye at all. The GPU divides and clips the same way, so
//! a batch drawn through one of these matrices is foreshortened, and its
//! texture sampled perspective-correct, without any of it being worked out
//! here.

use super::{DEGENERATE, Transform};

/// The least `W` a corner is kept at when bounding a projected box.
///
/// A point exactly at the eye's plane lands infinitely far out and one behind
/// it lands mirrored, so a box that reaches past the eye is cut where its `W`
/// falls to this before it is bounded, which is the part the GPU's own clip
/// keeps.
const NEAR: f32 = 1.0 / 1024.0;

impl Transform {
    /// A translation that also moves the plane `z` pixels towards the viewer.
    pub const fn translation_3d(x: f32, y: f32, z: f32) -> Self {
        Self::from_matrix([
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            x, y, z, 1.0,
        ])
    }

    /// A scale about the coordinate origin on all three axes.
    pub const fn scaling_3d(x: f32, y: f32, z: f32) -> Self {
        Self::from_matrix([
            x, 0.0, 0.0, 0.0, //
            0.0, y, 0.0, 0.0, //
            0.0, 0.0, z, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    /// A turn of `radians` about the axis through the coordinate origin
    /// towards `axis`, clockwise looking along it, as CSS's `rotate3d()`
    /// states it. An axis of no length turns nothing.
    pub fn rotation_3d(axis: [f32; 3], radians: f32) -> Self {
        let length = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        if length == 0.0 || !length.is_finite() {
            return Self::IDENTITY;
        }
        let [x, y, z] = axis.map(|component| component / length);
        let (sin, cos) = (radians / 2.0).sin_cos();
        let sc = sin * cos;
        let sq = sin * sin;
        Self::from_matrix([
            1.0 - 2.0 * (y * y + z * z) * sq,
            2.0 * (x * y * sq + z * sc),
            2.0 * (x * z * sq - y * sc),
            0.0,
            2.0 * (x * y * sq - z * sc),
            1.0 - 2.0 * (x * x + z * z) * sq,
            2.0 * (y * z * sq + x * sc),
            0.0,
            2.0 * (x * z * sq + y * sc),
            2.0 * (y * z * sq - x * sc),
            1.0 - 2.0 * (x * x + y * y) * sq,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ])
    }

    /// The perspective of an eye `distance` pixels in front of the plane,
    /// looking at the coordinate origin.
    ///
    /// A point `z` towards the eye gets `W = 1 - z / distance`, so it grows as
    /// it nears the eye and is behind it past there. CSS treats a distance
    /// under one pixel as one pixel, because nearer than that every point is
    /// magnified past anything a float can hold.
    pub fn perspective(distance: f32) -> Self {
        let mut matrix = Self::IDENTITY.matrix();
        matrix[11] = -1.0 / distance.max(1.0);
        Self::from_matrix(matrix)
    }

    /// This matrix with the depth it gives a point thrown away.
    ///
    /// A box drawn flat into its parent keeps where each of its points lands
    /// on the parent's plane and loses how far in front of or behind that
    /// plane it was, so a matrix that only ever meets points with no depth of
    /// their own drops its depth row and column. A matrix that keeps to the
    /// plane has neither, and comes back as it was.
    pub fn flattened(self) -> Self {
        let mut matrix = self.matrix();
        for index in [2, 6, 8, 9, 11, 14] {
            matrix[index] = 0.0;
        }
        matrix[10] = 1.0;
        Self::from_matrix(matrix)
    }

    /// Whether this matrix shows the viewer the back of the plane it maps.
    ///
    /// The plane faces the viewer along its normal `(0, 0, 1)`, and a normal
    /// is mapped by the inverse transpose, so the sign of the mapped normal's
    /// depth is the sign of the inverse's depth-to-depth entry. That entry is
    /// a cofactor over the determinant, which is why the test multiplies the
    /// two rather than inverting anything. It has to be asked of the matrix
    /// before [`Self::flattened`] throws the depth away.
    pub fn is_back_facing(&self) -> bool {
        let at = |row: usize, column: usize| self.matrix()[column * 4 + row];
        let cofactor = at(0, 0) * (at(1, 1) * at(3, 3) - at(1, 3) * at(3, 1))
            - at(0, 1) * (at(1, 0) * at(3, 3) - at(1, 3) * at(3, 0))
            + at(0, 3) * (at(1, 0) * at(3, 1) - at(1, 1) * at(3, 0));
        cofactor * determinant(&self.matrix()) < -f32::EPSILON
    }

    /// Where `point` lands, or `None` when it lands behind the eye.
    ///
    /// Through an [`Self::inverse`] this is the pointer's ray meeting a tilted
    /// plane: the inverse's `W` is one over the depth the plane point would
    /// be drawn at, so a ray that only meets the plane behind the eye gives a
    /// `W` of the wrong sign, and nothing drawn there can be under it.
    pub fn project(self, point: [f32; 2]) -> Option<[f32; 2]> {
        if self.affine().is_some() {
            return Some(self.apply(point));
        }
        let [x, y, w] = self.homogeneous(point);
        (w > 0.0 && w.is_finite()).then(|| [x / w, y / w])
    }

    /// `point` mapped, before the divide: its `X`, `Y` and `W`.
    pub(super) fn homogeneous(&self, [x, y]: [f32; 2]) -> [f32; 3] {
        let m = self.matrix();
        [
            m[0] * x + m[4] * y + m[12],
            m[1] * x + m[5] * y + m[13],
            m[3] * x + m[7] * y + m[15],
        ]
    }

    /// The bounds of `rect` projected, counting only the part of it in front
    /// of the eye, or an empty rectangle when none of it is.
    pub(super) fn projected_bounds(self, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        let corners = [
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ]
        .map(|corner| self.homogeneous(corner));
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        let mut hold = |[x, y, w]: [f32; 3]| {
            let point = [x / w, y / w];
            min = [min[0].min(point[0]), min[1].min(point[1])];
            max = [max[0].max(point[0]), max[1].max(point[1])];
        };
        // One edge of the quad at a time, against the plane `W = NEAR`: a
        // corner in front is kept, and an edge crossing the plane is kept up
        // to where it crosses.
        for (index, &from) in corners.iter().enumerate() {
            let to = corners[(index + 1) % corners.len()];
            if from[2] >= NEAR {
                hold(from);
            }
            if (from[2] >= NEAR) != (to[2] >= NEAR) {
                let t = (NEAR - from[2]) / (to[2] - from[2]);
                hold([
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t,
                    NEAR,
                ]);
            }
        }
        if min[0] > max[0] {
            return [0.0; 4];
        }
        [min[0], min[1], max[0] - min[0], max[1] - min[1]]
    }
}

/// `a` times `b`: the matrix that applies `b` and then `a`.
pub(super) fn product(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    std::array::from_fn(|index| {
        let (column, row) = (index / 4, index % 4);
        (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum()
    })
}

/// The 2x2 minors of the top two rows and of the bottom two, which both the
/// determinant and the adjugate are sums of.
struct Minors {
    top: [f32; 6],
    bottom: [f32; 6],
}

impl Minors {
    fn of(m: &[f32; 16]) -> Self {
        let at = |row: usize, column: usize| m[column * 4 + row];
        let pair = |r0: usize, r1: usize| {
            [
                at(r0, 0) * at(r1, 1) - at(r1, 0) * at(r0, 1),
                at(r0, 0) * at(r1, 2) - at(r1, 0) * at(r0, 2),
                at(r0, 0) * at(r1, 3) - at(r1, 0) * at(r0, 3),
                at(r0, 1) * at(r1, 2) - at(r1, 1) * at(r0, 2),
                at(r0, 1) * at(r1, 3) - at(r1, 1) * at(r0, 3),
                at(r0, 2) * at(r1, 3) - at(r1, 2) * at(r0, 3),
            ]
        };
        Self {
            top: pair(0, 1),
            bottom: pair(2, 3),
        }
    }

    fn determinant(&self) -> f32 {
        let [s0, s1, s2, s3, s4, s5] = self.top;
        let [c0, c1, c2, c3, c4, c5] = self.bottom;
        s0 * c5 - s1 * c4 + s2 * c3 + s3 * c2 - s4 * c1 + s5 * c0
    }
}

fn determinant(m: &[f32; 16]) -> f32 {
    Minors::of(m).determinant()
}

/// The inverse of `m`, or `None` when it has collapsed space onto something
/// thinner and there is nothing to undo.
pub(super) fn inverse(m: &[f32; 16]) -> Option<[f32; 16]> {
    let minors = Minors::of(m);
    let determinant = minors.determinant();
    if determinant.abs() < DEGENERATE || !determinant.is_finite() {
        return None;
    }
    let at = |row: usize, column: usize| m[column * 4 + row];
    let [s0, s1, s2, s3, s4, s5] = minors.top;
    let [c0, c1, c2, c3, c4, c5] = minors.bottom;
    // The adjugate, row by row of the inverse.
    let rows = [
        [
            at(1, 1) * c5 - at(1, 2) * c4 + at(1, 3) * c3,
            -at(0, 1) * c5 + at(0, 2) * c4 - at(0, 3) * c3,
            at(3, 1) * s5 - at(3, 2) * s4 + at(3, 3) * s3,
            -at(2, 1) * s5 + at(2, 2) * s4 - at(2, 3) * s3,
        ],
        [
            -at(1, 0) * c5 + at(1, 2) * c2 - at(1, 3) * c1,
            at(0, 0) * c5 - at(0, 2) * c2 + at(0, 3) * c1,
            -at(3, 0) * s5 + at(3, 2) * s2 - at(3, 3) * s1,
            at(2, 0) * s5 - at(2, 2) * s2 + at(2, 3) * s1,
        ],
        [
            at(1, 0) * c4 - at(1, 1) * c2 + at(1, 3) * c0,
            -at(0, 0) * c4 + at(0, 1) * c2 - at(0, 3) * c0,
            at(3, 0) * s4 - at(3, 1) * s2 + at(3, 3) * s0,
            -at(2, 0) * s4 + at(2, 1) * s2 - at(2, 3) * s0,
        ],
        [
            -at(1, 0) * c3 + at(1, 1) * c1 - at(1, 2) * c0,
            at(0, 0) * c3 - at(0, 1) * c1 + at(0, 2) * c0,
            -at(3, 0) * s3 + at(3, 1) * s1 - at(3, 2) * s0,
            at(2, 0) * s3 - at(2, 1) * s1 + at(2, 2) * s0,
        ],
    ];
    Some(std::array::from_fn(|index| {
        rows[index % 4][index / 4] / determinant
    }))
}

#[cfg(test)]
#[path = "../tests/transform/projective.rs"]
mod tests;
