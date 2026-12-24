//! Values kept beside a spline, one per point.

use alloc::vec::Vec;

/// One value per point of a spline, kept beside it rather than inside its points, so a
/// component that follows a spline adds its own per-point data without changing the
/// spline. The value at index `i` belongs to the spline's point `i`; the owner keeps the
/// two the same length.
#[derive(Debug, Clone, PartialEq)]
pub struct SplineData<T> {
    values: Vec<T>,
}

impl<T> Default for SplineData<T> {
    fn default() -> Self {
        Self { values: Vec::new() }
    }
}

impl<T> SplineData<T> {
    /// The data holding `values`, the first for the spline's first point.
    pub fn new(values: Vec<T>) -> Self {
        Self { values }
    }

    /// How many values the data holds.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the data holds no value.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The value of point `index`, or `None` past the values.
    pub fn get(&self, index: usize) -> Option<&T> {
        self.values.get(index)
    }

    /// Every value, in point order.
    pub fn values(&self) -> &[T] {
        &self.values
    }
}
