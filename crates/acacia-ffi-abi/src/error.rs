use core::fmt;

/// Why an FFI argument was rejected.
///
/// [`reason`](Self::reason) is a short static text. [`Display`](fmt::Display)
/// starts with the same text and adds the offending value, for example
/// `"null pointer with length 3"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgError {
    /// A null pointer where a value or a non-empty buffer was required.
    Null {
        /// The buffer length the caller passed, or `None` for a single value.
        len: Option<usize>,
    },
    /// A signed length below zero.
    NegativeLength {
        /// The length the caller passed.
        len: i64,
    },
    /// A length whose size in bytes exceeds `isize::MAX`, or that does not fit
    /// in `usize`.
    TooLarge {
        /// The length the caller passed, in elements.
        len: u64,
    },
    /// A pointer that is not aligned for the element type.
    Misaligned {
        /// The alignment the element type requires, in bytes.
        align: usize,
    },
    /// Bytes that are not valid UTF-8.
    InvalidUtf8 {
        /// The index of the first byte that is not part of valid UTF-8.
        valid_up_to: usize,
    },
}

impl ArgError {
    /// The static description of the error, without the offending value.
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::Null { .. } => "null pointer",
            Self::NegativeLength { .. } => "negative length",
            Self::TooLarge { .. } => "length too large",
            Self::Misaligned { .. } => "misaligned pointer",
            Self::InvalidUtf8 { .. } => "invalid UTF-8",
        }
    }
}

impl fmt::Display for ArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = self.reason();
        match *self {
            Self::Null { len: None } => f.write_str(reason),
            Self::Null { len: Some(len) } => write!(f, "{reason} with length {len}"),
            Self::NegativeLength { len } => write!(f, "{reason} {len}"),
            Self::TooLarge { len } => write!(f, "{reason}: {len}"),
            Self::Misaligned { align } => write!(f, "{reason} for alignment {align}"),
            Self::InvalidUtf8 { valid_up_to } => write!(f, "{reason} at byte {valid_up_to}"),
        }
    }
}

impl core::error::Error for ArgError {}
