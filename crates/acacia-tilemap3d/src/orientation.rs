//! The 24 orientations a [`Tilemap3D`](super::Tilemap3D) cell can take.
//!
//! Each orientation is a rotation that maps the cell grid onto itself. Its
//! index is `up * 4 + quarter_turns`: the cell first turns `quarter_turns`
//! times right-handed about +Y, then a tilt takes +Y to `up`, with the axes
//! in [`CellAxis`] order (+Y, -Y, +X, -X, +Z, -Z). The tilts are the
//! identity, 180 degrees about X, -90 about Z, +90 about Z, +90 about X and
//! -90 about X. Index 0 is the identity.
//!
//! `src/tests/fixtures/cell_orientations.txt` pins the table; the managed
//! `CellOrientation` matches the same file.

use std::ops::Mul;

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Matrix4x4, Quaternion, Vector3Int};
use glam::{Mat3, Mat4, Quat, Vec3};

/// A signed cell axis, in the order orientation indices use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum CellAxis {
    #[default]
    PositiveY,
    NegativeY,
    PositiveX,
    NegativeX,
    PositiveZ,
    NegativeZ,
}

impl CellAxis {
    /// Every axis, in index order.
    pub const ALL: &'static [Self] = &[
        Self::PositiveY,
        Self::NegativeY,
        Self::PositiveX,
        Self::NegativeX,
        Self::PositiveZ,
        Self::NegativeZ,
    ];

    /// The unit cell offset along the axis.
    pub const fn direction(self) -> Vector3Int {
        match self {
            Self::PositiveY => Vector3Int::UP,
            Self::NegativeY => Vector3Int::new(0, -1, 0),
            Self::PositiveX => Vector3Int::RIGHT,
            Self::NegativeX => Vector3Int::new(-1, 0, 0),
            Self::PositiveZ => Vector3Int::FORWARD,
            Self::NegativeZ => Vector3Int::new(0, 0, -1),
        }
    }
}

/// Rotation matrix rows, `rows[r][c]`.
type Rows = [[i8; 3]; 3];

/// The rotation of every orientation, by index.
const ROTATIONS: [Rows; CellOrientation::COUNT] = [
    [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
    [[0, 0, 1], [0, 1, 0], [-1, 0, 0]],
    [[-1, 0, 0], [0, 1, 0], [0, 0, -1]],
    [[0, 0, -1], [0, 1, 0], [1, 0, 0]],
    [[1, 0, 0], [0, -1, 0], [0, 0, -1]],
    [[0, 0, 1], [0, -1, 0], [1, 0, 0]],
    [[-1, 0, 0], [0, -1, 0], [0, 0, 1]],
    [[0, 0, -1], [0, -1, 0], [-1, 0, 0]],
    [[0, 1, 0], [-1, 0, 0], [0, 0, 1]],
    [[0, 1, 0], [0, 0, -1], [-1, 0, 0]],
    [[0, 1, 0], [1, 0, 0], [0, 0, -1]],
    [[0, 1, 0], [0, 0, 1], [1, 0, 0]],
    [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
    [[0, -1, 0], [0, 0, 1], [-1, 0, 0]],
    [[0, -1, 0], [-1, 0, 0], [0, 0, -1]],
    [[0, -1, 0], [0, 0, -1], [1, 0, 0]],
    [[1, 0, 0], [0, 0, -1], [0, 1, 0]],
    [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
    [[-1, 0, 0], [0, 0, 1], [0, 1, 0]],
    [[0, 0, -1], [-1, 0, 0], [0, 1, 0]],
    [[1, 0, 0], [0, 0, 1], [0, -1, 0]],
    [[0, 0, 1], [-1, 0, 0], [0, -1, 0]],
    [[-1, 0, 0], [0, 0, -1], [0, -1, 0]],
    [[0, 0, -1], [1, 0, 0], [0, -1, 0]],
];

/// One of the 24 axis-aligned rotations of a cell.
///
/// The default is the identity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CellOrientation(u8);

impl CellOrientation {
    /// The number of orientations.
    pub const COUNT: usize = 24;
    /// No rotation.
    pub const IDENTITY: Self = Self(0);
    /// A right-handed quarter turn about the world X axis.
    const X_TURN: Self = Self(16);
    /// A right-handed quarter turn about the world Y axis.
    const Y_TURN: Self = Self(1);
    /// A right-handed quarter turn about the world Z axis.
    const Z_TURN: Self = Self(12);

    /// The orientation at `index`, or `None` unless `index < 24`.
    pub const fn new(index: u8) -> Option<Self> {
        if (index as usize) < Self::COUNT {
            Some(Self(index))
        } else {
            None
        }
    }

    /// The orientation that turns `quarter_turns` times about +Y and then
    /// takes +Y to `up`, or `None` unless `quarter_turns < 4`.
    pub const fn from_up(up: CellAxis, quarter_turns: u8) -> Option<Self> {
        if quarter_turns > 3 {
            return None;
        }
        Some(Self(up as u8 * 4 + quarter_turns))
    }

    pub const fn index(self) -> u8 {
        self.0
    }

    /// The axis the cell's +Y turns to.
    pub const fn up(self) -> CellAxis {
        CellAxis::ALL[(self.0 / 4) as usize]
    }

    /// The quarter turns about +Y applied before the tilt, 0 to 3.
    pub const fn quarter_turns(self) -> u8 {
        self.0 % 4
    }

    /// The rotation matrix rows, `rows()[r][c]`. Every entry is -1, 0 or 1.
    pub fn rows(self) -> [[i32; 3]; 3] {
        ROTATIONS[self.0 as usize].map(|row| row.map(i32::from))
    }

    /// The orientation whose rotation matrix has `rows`, or `None` when no
    /// orientation does.
    pub fn from_rows(rows: [[i32; 3]; 3]) -> Option<Self> {
        (0..Self::COUNT as u8)
            .map(Self)
            .find(|orientation| orientation.rows() == rows)
    }

    /// The rotation as a [`Matrix4x4`].
    pub fn to_matrix(self) -> Matrix4x4 {
        Mat4::from_mat3(self.to_mat3()).to_script()
    }

    pub(crate) fn to_mat3(self) -> Mat3 {
        let m = self.rows().map(|row| row.map(|v| v as f32));
        Mat3::from_cols(
            Vec3::new(m[0][0], m[1][0], m[2][0]),
            Vec3::new(m[0][1], m[1][1], m[2][1]),
            Vec3::new(m[0][2], m[1][2], m[2][2]),
        )
    }

    /// The rotation as a unit quaternion.
    pub fn to_quaternion(self) -> Quaternion {
        Quat::from_mat3(&self.to_mat3()).to_script()
    }

    /// Rotate a cell offset. Each component of the result is a component of
    /// `offset` or its negation, wrapping at `i32::MIN`.
    pub fn rotate(self, offset: Vector3Int) -> Vector3Int {
        let v = offset.to_array();
        let rows = self.rows();
        Vector3Int::from_array(rows.map(|row| (0..3).fold(0i32, |sum, c| sum.wrapping_add(row[c].wrapping_mul(v[c])))))
    }

    /// The orientation that undoes this one.
    pub fn inverse(self) -> Self {
        let m = self.rows();
        Self::from_rows(std::array::from_fn(|r| std::array::from_fn(|c| m[c][r])))
            .expect("the orientations hold every inverse")
    }

    /// The orientation nearest to `rotation`: the one with the largest
    /// `trace(R^T * M)`, where `M` is the rotation's matrix. Ties and a
    /// non-finite rotation go to the lowest index.
    pub fn from_rotation(rotation: Quaternion) -> Self {
        let m = Mat3::from_quat(rotation.to_glam());
        let at = |r: usize, c: usize| m.col(c)[r];
        let mut best = (Self::IDENTITY, f32::NEG_INFINITY);
        for orientation in (0..Self::COUNT as u8).map(Self) {
            let rows = orientation.rows();
            let trace: f32 = (0..3)
                .flat_map(|r| (0..3).map(move |c| (r, c)))
                .map(|(r, c)| rows[r][c] as f32 * at(r, c))
                .sum();
            if trace > best.1 {
                best = (orientation, trace);
            }
        }
        best.0
    }

    /// This orientation turned `quarter_turns` times right-handed about the
    /// world X axis; negative turns go the other way.
    pub fn rotate_x(self, quarter_turns: i32) -> Self {
        Self::X_TURN.pow(quarter_turns) * self
    }

    /// This orientation turned about the world Y axis.
    pub fn rotate_y(self, quarter_turns: i32) -> Self {
        Self::Y_TURN.pow(quarter_turns) * self
    }

    /// This orientation turned about the world Z axis.
    pub fn rotate_z(self, quarter_turns: i32) -> Self {
        Self::Z_TURN.pow(quarter_turns) * self
    }

    fn pow(self, quarter_turns: i32) -> Self {
        (0..quarter_turns.rem_euclid(4)).fold(Self::IDENTITY, |turned, _| self * turned)
    }
}

/// `a * b` applies `b` first, then `a`, like the matrix product.
impl Mul for CellOrientation {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        let (a, b) = (self.rows(), rhs.rows());
        let product = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()));
        Self::from_rows(product).expect("the orientations are closed under composition")
    }
}
