//! The canonical transform of a UI subtree, and the point it turns about.
//!
//! Everything that maps a box into canvas space -- paint, clipping, hit
//! testing, focus geometry and the bounds a screen reader is handed -- reads
//! one representation, and this is it. A transform never changes layout: a
//! box is laid out where its ancestors put it, and the whole subtree is
//! mapped afterwards, so the transform of an element is the transform of
//! everything inside it composed with its own.
//!
//! The representation is a 4x4 matrix rather than the list of operations an
//! author wrote. A list is what `transform: translate(...) rotateY(...)` says;
//! the matrix is what it means, and it is the only form a consumer ever sees.
//! Composing two of them is one multiply, and a subtree that transforms
//! nothing composes to [`Transform::IDENTITY`], which every consumer can and
//! does take the cheap path for.
//!
//! Most boxes never leave the plane, and a matrix that keeps to it -- the 2D
//! affine maps `translate`, `scale` and `rotate` build -- goes through the
//! same arithmetic it always did, so a flat page maps to exactly the numbers
//! it did before anything here could tilt. Only a matrix that tilts the plane
//! or carries perspective takes the projective path.

use serde::{Deserialize, Serialize};

use crate::computed::ComputedStyle;
use crate::dimension::Angle;
use crate::property::LengthPercentage;

mod interpolate;
mod projective;

/// The scale below which a matrix is treated as having collapsed: a subtree
/// scaled this flat has no inverse worth computing, and nothing can be hit
/// inside it.
const DEGENERATE: f32 = 1.0e-6;

/// One subtree's map into the space its parent is drawn in.
///
/// The sixteen numbers are the matrix's four columns, one after another, the
/// order every GPU API takes a matrix in: `m[column * 4 + row]`. A point
/// `(x, y)` of a box is `(x, y, 0, 1)`, and it lands at `(X / W, Y / W)` of
/// the `(X, Y, Z, W)` the matrix maps it to. A 2D affine map `[a, b, c, d,
/// tx, ty]` -- `(x, y)` to `(a*x + c*y + tx, b*x + d*y + ty)` -- fills
/// `m[0]`, `m[1]`, `m[4]`, `m[5]`, `m[12]` and `m[13]` and leaves the rest as
/// the identity has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    matrix: [f32; 16],
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    /// The transform that moves nothing. Every box has this one until a rule
    /// says otherwise, and a consumer that finds it can skip its own mapping
    /// entirely.
    pub const IDENTITY: Self = Self::from_affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// A transform from the sixteen numbers themselves, column by column, for
    /// a caller that has already composed them.
    pub const fn from_matrix(matrix: [f32; 16]) -> Self {
        Self { matrix }
    }

    /// The 2D affine map `[a, b, c, d, tx, ty]`, which sends `(x, y)` to
    /// `(a*x + c*y + tx, b*x + d*y + ty)`.
    pub const fn from_affine([a, b, c, d, tx, ty]: [f32; 6]) -> Self {
        Self {
            matrix: [
                a, b, 0.0, 0.0, //
                c, d, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                tx, ty, 0.0, 1.0,
            ],
        }
    }

    /// The sixteen numbers, column by column, the order a GPU wants them in.
    pub const fn matrix(&self) -> [f32; 16] {
        self.matrix
    }

    /// The six numbers of the 2D affine map this is, or `None` when it tilts
    /// the plane out of itself or carries perspective.
    pub fn affine(&self) -> Option<[f32; 6]> {
        let m = &self.matrix;
        let flat = m[2] == 0.0
            && m[3] == 0.0
            && m[6] == 0.0
            && m[7] == 0.0
            && m[8] == 0.0
            && m[9] == 0.0
            && m[10] == 1.0
            && m[11] == 0.0
            && m[14] == 0.0
            && m[15] == 1.0;
        flat.then_some([m[0], m[1], m[4], m[5], m[12], m[13]])
    }

    /// A pure translation.
    pub const fn translation(x: f32, y: f32) -> Self {
        Self::from_affine([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// A pure scale about the coordinate origin. Use [`Self::about`] to scale
    /// about anything else.
    pub const fn scaling(x: f32, y: f32) -> Self {
        Self::from_affine([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    /// A pure rotation about the coordinate origin, clockwise in the canvas's
    /// y-down space, which is the direction CSS gives a positive angle.
    pub fn rotation(radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::from_affine([cos, sin, -sin, cos, 0.0, 0.0])
    }

    /// Whether this transform moves nothing.
    pub fn is_identity(&self) -> bool {
        self.matrix == Self::IDENTITY.matrix
    }

    /// This transform followed by `next`.
    ///
    /// The result maps a point exactly as applying this one and then `next`
    /// would, which is what makes an ancestor chain a single matrix: each box
    /// hands its children its own transform followed by nothing else.
    pub fn then(self, next: Self) -> Self {
        let (Some([a1, b1, c1, d1, tx1, ty1]), Some([a2, b2, c2, d2, tx2, ty2])) =
            (self.affine(), next.affine())
        else {
            return Self::from_matrix(projective::product(&next.matrix, &self.matrix));
        };
        Self::from_affine([
            a2 * a1 + c2 * b1,
            b2 * a1 + d2 * b1,
            a2 * c1 + c2 * d1,
            b2 * c1 + d2 * d1,
            a2 * tx1 + c2 * ty1 + tx2,
            b2 * tx1 + d2 * ty1 + ty2,
        ])
    }

    /// This transform performed about `origin` rather than about the
    /// coordinate origin.
    ///
    /// `origin` is a point in the same space the transform is applied in, so a
    /// box turning about its own centre passes its centre in that space and
    /// nothing has to re-base the coordinates around it.
    pub fn about(self, origin: [f32; 2]) -> Self {
        Self::translation(-origin[0], -origin[1])
            .then(self)
            .then(Self::translation(origin[0], origin[1]))
    }

    /// Where `point` lands.
    ///
    /// A point that lands behind the eye of a perspective has no place on the
    /// canvas; [`Self::project`] is the question that can say so.
    pub fn apply(self, point: [f32; 2]) -> [f32; 2] {
        if let Some([a, b, c, d, tx, ty]) = self.affine() {
            return [
                a * point[0] + c * point[1] + tx,
                b * point[0] + d * point[1] + ty,
            ];
        }
        let [x, y, w] = self.homogeneous(point);
        [x / w, y / w]
    }

    /// The transform that undoes this one, or `None` when it has collapsed the
    /// plane onto a line or a point and there is nothing to undo.
    ///
    /// This is what a pointer goes through: a point is in canvas space and the
    /// box it might have hit is in its own, so the point is mapped back rather
    /// than every box being mapped forward. Undoing a tilted plane once it is
    /// [`Self::flattened`] is casting the pointer's ray at it: the inverse
    /// sends a canvas point to where the ray through it meets the plane, and
    /// [`Self::project`] says whether it met it in front of the eye.
    pub fn inverse(self) -> Option<Self> {
        let Some([a, b, c, d, tx, ty]) = self.affine() else {
            return projective::inverse(&self.matrix).map(Self::from_matrix);
        };
        let determinant = a * d - b * c;
        if determinant.abs() < DEGENERATE || !determinant.is_finite() {
            return None;
        }
        Some(Self::from_affine([
            d / determinant,
            -b / determinant,
            -c / determinant,
            a / determinant,
            (c * ty - d * tx) / determinant,
            (b * tx - a * ty) / determinant,
        ]))
    }

    /// The smallest axis-aligned rectangle holding the mapped `rect`, given as
    /// `[x, y, width, height]`.
    ///
    /// A transform that only translates and scales maps a rectangle onto a
    /// rectangle, so this is exact for it. A rotated one is not a rectangle at
    /// all, and the bounds are what an axis-aligned consumer -- a scissor, a
    /// focus ring, the bounds a screen reader reads out -- can carry. A
    /// projected one is bounded by the part of it in front of the eye, and is
    /// empty when none of it is.
    pub fn map_rect(self, rect: [f32; 4]) -> [f32; 4] {
        if self.is_identity() {
            return rect;
        }
        if self.affine().is_none() {
            return self.projected_bounds(rect);
        }
        let [x, y, width, height] = rect;
        let corners = [
            self.apply([x, y]),
            self.apply([x + width, y]),
            self.apply([x, y + height]),
            self.apply([x + width, y + height]),
        ];
        let mut min = corners[0];
        let mut max = corners[0];
        for corner in &corners[1..] {
            min[0] = min[0].min(corner[0]);
            min[1] = min[1].min(corner[1]);
            max[0] = max[0].max(corner[0]);
            max[1] = max[1].max(corner[1]);
        }
        [min[0], min[1], max[0] - min[0], max[1] - min[1]]
    }
}

/// One operation of an authored `transform` list.
///
/// A skew and the 2D `matrix()` are deliberately absent: nothing downstream
/// would refuse them, but no grammar produces one, so there is no operation
/// here that no author can write. The 3D functions CSS spells several ways
/// are stored one way each: `rotateZ()` is [`Self::Rotate`], the turn in the
/// plane it is; `translate3d()` is a [`Self::Translate`] and a
/// [`Self::TranslateZ`], which commute; `scaleZ()` is a [`Self::Scale3d`] and
/// `rotateX()` and `rotateY()` are a [`Self::Rotate3d`] about their axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum TransformOp {
    /// `translate()`. Percentages are of the box's own border box, the axis
    /// each is written on.
    Translate(LengthPercentage, LengthPercentage),
    /// `scale()`.
    Scale(f32, f32),
    /// `rotate()` and `rotateZ()`.
    Rotate(Angle),
    /// `translateZ()`, and the depth of `translate3d()`. A box has no depth to
    /// be a percentage of, so the distance towards the viewer is pixels.
    TranslateZ(f32),
    /// `scale3d()` and `scaleZ()`.
    Scale3d(f32, f32, f32),
    /// `rotate3d()`, `rotateX()` and `rotateY()`: a turn about the axis
    /// through the origin towards `[x, y, z]`, clockwise looking along it.
    Rotate3d([f32; 3], Angle),
    /// `perspective()`, the distance in pixels from the plane to the eye.
    Perspective(f32),
    /// `matrix3d()`, its sixteen numbers in the column order CSS writes them.
    Matrix3d([f32; 16]),
}

impl TransformOp {
    /// This operation as a matrix about the coordinate origin, for a box of
    /// `size`.
    pub fn matrix(self, size: [f32; 2]) -> Transform {
        match self {
            Self::Translate(x, y) => {
                Transform::translation(resolve(x, size[0]), resolve(y, size[1]))
            }
            Self::Scale(x, y) => Transform::scaling(x, y),
            Self::Rotate(angle) => Transform::rotation(angle.radians()),
            Self::TranslateZ(z) => Transform::translation_3d(0.0, 0.0, z),
            Self::Scale3d(x, y, z) => Transform::scaling_3d(x, y, z),
            Self::Rotate3d(axis, angle) => Transform::rotation_3d(axis, angle.radians()),
            Self::Perspective(distance) => Transform::perspective(distance),
            Self::Matrix3d(matrix) => Transform::from_matrix(matrix),
        }
    }
}

/// An authored `transform`: its operations in the order they were written.
///
/// CSS applies a list right to left -- the last operation written is the one a
/// point goes through first -- and the empty list is `none`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TransformList(Vec<TransformOp>);

impl TransformList {
    /// The list that transforms nothing, which is what `none` computes to.
    pub const NONE: Self = Self(Vec::new());

    /// The list of `ops`, in the order they were written.
    pub fn new(ops: Vec<TransformOp>) -> Self {
        Self(ops)
    }

    /// Whether this list transforms nothing.
    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }

    /// The operations, in the order they were written.
    pub fn ops(&self) -> &[TransformOp] {
        &self.0
    }

    /// The one matrix this whole list works out to for a box of `size`, about
    /// the coordinate origin.
    pub fn matrix(&self, size: [f32; 2]) -> Transform {
        let mut matrix = Transform::IDENTITY;
        for op in &self.0 {
            matrix = op.matrix(size).then(matrix);
        }
        matrix
    }
}

/// An authored `translate`.
///
/// It is the same movement `transform: translate()` writes, kept as its own
/// property so a rule can move a box without restating the rest of its
/// transform.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Translate {
    pub x: LengthPercentage,
    pub y: LengthPercentage,
}

impl Default for Translate {
    /// `none`: the box stays where it was laid out.
    fn default() -> Self {
        Self {
            x: LengthPercentage::Px(0.0),
            y: LengthPercentage::Px(0.0),
        }
    }
}

/// An authored `scale`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scale {
    pub x: f32,
    pub y: f32,
}

impl Default for Scale {
    /// `none`: the box keeps the size it was laid out at.
    fn default() -> Self {
        Self { x: 1.0, y: 1.0 }
    }
}

impl ComputedStyle {
    /// The one matrix this box's transform properties work out to for a border
    /// box of `size`, about that box's own top-left corner.
    ///
    /// The individual properties compose ahead of the list, in the order CSS
    /// states them: `translate`, then `rotate`, then `scale`, then `transform`.
    /// A point therefore goes through the list first and the translation last,
    /// whichever order the rules that set them were written in.
    ///
    /// The point the whole thing turns about is not applied here. `transform-origin`
    /// is a fraction of a box whose position only an ancestor walk knows, so
    /// the conjugation happens where that position is accumulated and this
    /// answers about the origin.
    pub fn resolved_transform(&self, size: [f32; 2]) -> Transform {
        if self.transform.is_none()
            && self.translate == Translate::default()
            && self.scale == Scale::default()
            && self.rotate == Angle::ZERO
        {
            return Transform::IDENTITY;
        }
        self.transform
            .matrix(size)
            .then(Transform::scaling(self.scale.x, self.scale.y))
            .then(Transform::rotation(self.rotate.radians()))
            .then(Transform::translation(
                resolve(self.translate.x, size[0]),
                resolve(self.translate.y, size[1]),
            ))
    }
}

/// The point a box's transform turns, scales and skews about.
///
/// Percentages are of the box's own border box, which is why this is a pair of
/// [`LengthPercentage`] rather than a resolved point: the box has to be laid
/// out before the point it turns about is known.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformOrigin {
    pub x: LengthPercentage,
    pub y: LengthPercentage,
}

impl Default for TransformOrigin {
    /// CSS turns a box about its centre unless told otherwise.
    fn default() -> Self {
        Self {
            x: LengthPercentage::Percent(50.0),
            y: LengthPercentage::Percent(50.0),
        }
    }
}

impl TransformOrigin {
    /// The point this origin names inside a border box of `size`, relative to
    /// that box's own top-left corner.
    pub fn resolve(&self, size: [f32; 2]) -> [f32; 2] {
        [resolve(self.x, size[0]), resolve(self.y, size[1])]
    }
}

/// An authored `perspective`: how far in front of a box the eye its children
/// are seen from stands.
///
/// It is the box's children that are seen through it, not the box: a tilted
/// child of a box with a perspective foreshortens, and the box itself is
/// drawn as its own parent sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Perspective {
    /// `none`: the children are seen from infinitely far away, so a tilt
    /// narrows them without foreshortening.
    #[default]
    None,
    /// The distance from the box's plane to the eye, in pixels.
    Distance(f32),
}

impl Perspective {
    /// The matrix the children are seen through, about the coordinate origin,
    /// or `None` for `none`.
    pub fn matrix(self) -> Option<Transform> {
        match self {
            Self::None => None,
            Self::Distance(distance) => Some(Transform::perspective(distance)),
        }
    }
}

/// An authored `backface-visibility`: whether a box turned away from the
/// viewer is drawn, mirrored, or not at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackfaceVisibility {
    /// The box is drawn whichever way it faces.
    #[default]
    Visible,
    /// A box whose back faces the viewer is neither drawn nor hit, and
    /// neither is anything inside it.
    Hidden,
}

fn resolve(length: LengthPercentage, reference: f32) -> f32 {
    match length {
        LengthPercentage::Px(px) => px,
        LengthPercentage::Percent(percent) => reference * percent / 100.0,
    }
}

#[cfg(test)]
#[path = "tests/transform/mod.rs"]
mod tests;
