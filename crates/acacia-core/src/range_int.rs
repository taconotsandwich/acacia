/// A run of `length` indices from `start`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RangeInt {
    pub start: i32,
    pub length: i32,
}

impl RangeInt {
    /// The run of `length` indices from `start`.
    pub const fn new(start: i32, length: i32) -> Self {
        Self { start, length }
    }

    /// The index after the last, `start + length`.
    pub const fn end(self) -> i32 {
        self.start + self.length
    }
}

#[cfg(test)]
#[path = "tests/range_int.rs"]
mod tests;
