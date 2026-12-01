use core::fmt;
use glam::IVec2;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A rectangle of integer cells: `position` is its min cell and `size` its
/// cell count on each axis, so the max corner is exclusive.
///
/// Every value is representable: the size is never negative and
/// `position + size` never overflows `i32`. A zero size on either axis is
/// an empty rectangle that holds no cell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct RectInt {
    position: IVec2,
    size: IVec2,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RectIntRepr {
    position: IVec2,
    size: IVec2,
}

impl Serialize for RectInt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        RectIntRepr {
            position: self.position,
            size: self.size,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RectInt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let repr = RectIntRepr::deserialize(deserializer)?;
        Self::try_new(repr.position, repr.size).ok_or_else(|| {
            serde::de::Error::custom("RectInt size must be non-negative and position + size must fit in i32")
        })
    }
}

impl RectInt {
    /// Rectangle from its min cell and size.
    ///
    /// # Panics
    ///
    /// When a size component is negative or `position + size` overflows
    /// `i32`; [`Self::try_new`] reports the same cases as `None`.
    pub fn new(position: IVec2, size: IVec2) -> Self {
        Self::try_new(position, size).unwrap_or_else(|| {
            panic!(
                "RectInt({}, {}, {}, {}) is not representable",
                position.x, position.y, size.x, size.y
            )
        })
    }

    /// Rectangle from its min cell and size, or `None` when a size
    /// component is negative or `position + size` overflows `i32`.
    pub fn try_new(position: IVec2, size: IVec2) -> Option<Self> {
        if size.x < 0 || size.y < 0 {
            return None;
        }
        position.x.checked_add(size.x)?;
        position.y.checked_add(size.y)?;
        Some(Self { position, size })
    }

    /// Rectangle from its min cell and exclusive max corner, or `None` when
    /// `max` lies below `min` on an axis or the size overflows `i32`.
    pub fn from_min_max(min: IVec2, max: IVec2) -> Option<Self> {
        let size = IVec2::new(max.x.checked_sub(min.x)?, max.y.checked_sub(min.y)?);
        Self::try_new(min, size)
    }

    /// The min cell, the same as [`Self::min`].
    pub fn position(self) -> IVec2 {
        self.position
    }

    /// The cell count on each axis.
    pub fn size(self) -> IVec2 {
        self.size
    }

    /// The min cell, the same as [`Self::position`].
    pub fn min(self) -> IVec2 {
        self.position
    }

    /// The exclusive max corner, `position + size`.
    pub fn max(self) -> IVec2 {
        self.position + self.size
    }

    /// Returns `true` when either axis has zero extent.
    pub fn is_empty(self) -> bool {
        self.size.x == 0 || self.size.y == 0
    }

    /// Number of cells, `size.x * size.y`, saturating on targets whose
    /// `usize` cannot hold it.
    pub fn cell_count(self) -> usize {
        (self.size.x as usize).saturating_mul(self.size.y as usize)
    }

    /// Returns `true` when `cell` lies within `[min, max)`.
    pub fn contains(self, cell: IVec2) -> bool {
        cell.cmpge(self.min()).all() && cell.cmplt(self.max()).all()
    }

    /// Row-major index of `cell` among this rectangle's cells (x fastest),
    /// or `None` when the rectangle does not hold it.
    pub fn index_of(self, cell: IVec2) -> Option<usize> {
        if !self.contains(cell) {
            return None;
        }
        let local = cell - self.position;
        Some(local.y as usize * self.size.x as usize + local.x as usize)
    }

    /// The smallest rectangle holding this one and `cell`, or `None` when it
    /// is not representable. An empty rectangle grows to the single cell.
    pub fn encapsulate(self, cell: IVec2) -> Option<Self> {
        let end = IVec2::new(cell.x.checked_add(1)?, cell.y.checked_add(1)?);
        if self.is_empty() {
            return Self::from_min_max(cell, end);
        }
        Self::from_min_max(self.min().min(cell), self.max().max(end))
    }

    /// The cells both rectangles hold, or the empty rectangle at the origin
    /// (`RectInt::default()`) when they share none.
    pub fn intersect(self, other: Self) -> Self {
        let min = self.min().max(other.min());
        let max = self.max().min(other.max());
        if min.cmpge(max).any() {
            return Self::default();
        }
        Self {
            position: min,
            size: max - min,
        }
    }

    /// Every cell in row-major order, x fastest: the order of
    /// [`Self::index_of`].
    pub fn cells(self) -> impl Iterator<Item = IVec2> {
        let (min, max) = (self.min(), self.max());
        (min.y..max.y).flat_map(move |y| (min.x..max.x).map(move |x| IVec2::new(x, y)))
    }
}

impl fmt::Display for RectInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RectInt({}, {}, {}, {})",
            self.position.x, self.position.y, self.size.x, self.size.y
        )
    }
}

#[cfg(test)]
#[path = "tests/rect_int/mod.rs"]
mod tests;
