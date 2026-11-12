use crate::ArgError;

/// A length type the buffer readers accept.
///
/// Sealed. It is implemented for `i32`, `i64`, `isize`, `u32`, `u64` and
/// `usize`, the length types the managed bindings pass.
pub trait Len: Copy + sealed::Sealed {
    /// Converts the length to an element count.
    ///
    /// # Errors
    ///
    /// [`ArgError::NegativeLength`] for a value below zero, and
    /// [`ArgError::TooLarge`] for a value that does not fit in `usize`.
    fn to_usize(self) -> Result<usize, ArgError>;
}

mod sealed {
    pub trait Sealed {}

    impl Sealed for i32 {}
    impl Sealed for i64 {}
    impl Sealed for isize {}
    impl Sealed for u32 {}
    impl Sealed for u64 {}
    impl Sealed for usize {}
}

fn signed(len: i64) -> Result<usize, ArgError> {
    match u64::try_from(len) {
        Ok(len) => unsigned(len),
        Err(_) => Err(ArgError::NegativeLength { len }),
    }
}

fn unsigned(len: u64) -> Result<usize, ArgError> {
    usize::try_from(len).map_err(|_| ArgError::TooLarge { len })
}

impl Len for i32 {
    fn to_usize(self) -> Result<usize, ArgError> {
        signed(i64::from(self))
    }
}

impl Len for i64 {
    fn to_usize(self) -> Result<usize, ArgError> {
        signed(self)
    }
}

impl Len for isize {
    fn to_usize(self) -> Result<usize, ArgError> {
        // Lossless: `isize` is at most 64 bits wide on every Rust target.
        signed(self as i64)
    }
}

impl Len for u32 {
    fn to_usize(self) -> Result<usize, ArgError> {
        unsigned(u64::from(self))
    }
}

impl Len for u64 {
    fn to_usize(self) -> Result<usize, ArgError> {
        unsigned(self)
    }
}

impl Len for usize {
    fn to_usize(self) -> Result<usize, ArgError> {
        Ok(self)
    }
}
