use core::fmt;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Vector3Int;

/// A box of integer cells: `position` is its min cell and `size` its cell
/// count on each axis, so the max corner is exclusive.
///
/// Every value is representable: the size is never negative and
/// `position + size` never overflows `i32`. A zero size on any axis is an
/// empty box that holds no cell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BoundsInt {
    position: Vector3Int,
    size: Vector3Int,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundsIntRepr {
    position: Vector3Int,
    size: Vector3Int,
}

impl Serialize for BoundsInt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        BoundsIntRepr {
            position: self.position,
            size: self.size,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for BoundsInt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let repr = BoundsIntRepr::deserialize(deserializer)?;
        Self::try_new(repr.position, repr.size).ok_or_else(|| {
            serde::de::Error::custom("BoundsInt size must be non-negative and position + size must fit in i32")
        })
    }
}

impl BoundsInt {
    /// Box from its min cell and size.
    ///
    /// # Panics
    ///
    /// When a size component is negative or `position + size` overflows
    /// `i32`; [`Self::try_new`] reports the same cases as `None`.
    pub fn new(position: Vector3Int, size: Vector3Int) -> Self {
        Self::try_new(position, size).unwrap_or_else(|| {
            panic!(
                "BoundsInt({}, {}, {}, {}, {}, {}) is not representable",
                position.x, position.y, position.z, size.x, size.y, size.z
            )
        })
    }

    /// Box from its min cell and size, or `None` when a size component is
    /// negative or `position + size` overflows `i32`.
    pub fn try_new(position: Vector3Int, size: Vector3Int) -> Option<Self> {
        if size.x < 0 || size.y < 0 || size.z < 0 {
            return None;
        }
        position.x.checked_add(size.x)?;
        position.y.checked_add(size.y)?;
        position.z.checked_add(size.z)?;
        Some(Self { position, size })
    }

    /// Box from its min cell and exclusive max corner.
    ///
    /// # Panics
    ///
    /// When `max` lies below `min` on an axis or the size overflows `i32`;
    /// [`Self::try_from_min_max`] reports the same cases as `None`.
    pub fn from_min_max(min: Vector3Int, max: Vector3Int) -> Self {
        Self::try_from_min_max(min, max).unwrap_or_else(|| {
            panic!(
                "BoundsInt from ({}, {}, {}) to ({}, {}, {}) is not representable",
                min.x, min.y, min.z, max.x, max.y, max.z
            )
        })
    }

    /// Box from its min cell and exclusive max corner, or `None` when `max`
    /// lies below `min` on an axis or the size overflows `i32`.
    pub fn try_from_min_max(min: Vector3Int, max: Vector3Int) -> Option<Self> {
        let size = Vector3Int::new(
            max.x.checked_sub(min.x)?,
            max.y.checked_sub(min.y)?,
            max.z.checked_sub(min.z)?,
        );
        Self::try_new(min, size)
    }

    /// The min cell, the same as [`Self::min`].
    pub fn position(self) -> Vector3Int {
        self.position
    }

    /// The cell count on each axis.
    pub fn size(self) -> Vector3Int {
        self.size
    }

    /// The min cell, the same as [`Self::position`].
    pub fn min(self) -> Vector3Int {
        self.position
    }

    /// The exclusive max corner, `position + size`.
    pub fn max(self) -> Vector3Int {
        self.position + self.size
    }

    /// Returns `true` when any axis has zero extent.
    pub fn is_empty(self) -> bool {
        self.size.x == 0 || self.size.y == 0 || self.size.z == 0
    }

    /// Number of cells, `size.x * size.y * size.z`, saturating on targets
    /// whose `usize` cannot hold it.
    pub fn cell_count(self) -> usize {
        (self.size.x as usize)
            .saturating_mul(self.size.y as usize)
            .saturating_mul(self.size.z as usize)
    }

    /// Returns `true` when `cell` lies within `[min, max)`.
    pub fn contains(self, cell: Vector3Int) -> bool {
        let (min, max) = (self.min(), self.max());
        (min.x..max.x).contains(&cell.x) && (min.y..max.y).contains(&cell.y) && (min.z..max.z).contains(&cell.z)
    }

    /// Row-major index of `cell` among this box's cells (x fastest, then y,
    /// then z), or `None` when the box does not hold it.
    pub fn index_of(self, cell: Vector3Int) -> Option<usize> {
        if !self.contains(cell) {
            return None;
        }
        let local = cell - self.position;
        let (width, height) = (self.size.x as usize, self.size.y as usize);
        Some((local.z as usize * height + local.y as usize) * width + local.x as usize)
    }

    /// The smallest box holding this one and `cell`, or `None` when it is
    /// not representable. An empty box grows to the single cell.
    pub fn encapsulate(self, cell: Vector3Int) -> Option<Self> {
        let end = Vector3Int::new(cell.x.checked_add(1)?, cell.y.checked_add(1)?, cell.z.checked_add(1)?);
        if self.is_empty() {
            return Self::try_from_min_max(cell, end);
        }
        Self::try_from_min_max(self.min().min(cell), self.max().max(end))
    }

    /// The cells both boxes hold, or the empty box at the origin
    /// (`BoundsInt::default()`) when they share none.
    pub fn intersect(self, other: Self) -> Self {
        let min = self.min().max(other.min());
        let max = self.max().min(other.max());
        if min.x >= max.x || min.y >= max.y || min.z >= max.z {
            return Self::default();
        }
        Self {
            position: min,
            size: max - min,
        }
    }

    /// Every cell in row-major order, x fastest, then y, then z: the order
    /// of [`Self::index_of`].
    pub fn cells(self) -> impl Iterator<Item = Vector3Int> {
        let (min, max) = (self.min(), self.max());
        (min.z..max.z)
            .flat_map(move |z| (min.y..max.y).flat_map(move |y| (min.x..max.x).map(move |x| Vector3Int::new(x, y, z))))
    }
}

impl fmt::Display for BoundsInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "BoundsInt({}, {}, {}, {}, {}, {})",
            self.position.x, self.position.y, self.position.z, self.size.x, self.size.y, self.size.z
        )
    }
}

#[cfg(test)]
#[path = "tests/bounds_int/mod.rs"]
mod tests;
