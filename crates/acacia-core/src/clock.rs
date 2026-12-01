use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// Maximum UTF-8 byte length of a [`ClockId`] name.
pub const MAX_CLOCK_NAME_LEN: usize = 64;

/// Validation error returned when constructing a [`ClockId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClockIdError {
    #[error("clock name must not be empty")]
    Empty,
    #[error("clock name length {len} exceeds maximum {MAX_CLOCK_NAME_LEN} bytes")]
    TooLong { len: usize },
    #[error("clock name contains invalid control characters or surrounding whitespace")]
    InvalidName,
}

const fn validate_bytes(bytes: &[u8]) -> Result<(), ClockIdError> {
    if bytes.is_empty() {
        return Err(ClockIdError::Empty);
    }
    if bytes.len() > MAX_CLOCK_NAME_LEN {
        return Err(ClockIdError::TooLong { len: bytes.len() });
    }
    if is_ascii_ws(bytes[0]) || is_ascii_ws(bytes[bytes.len() - 1]) {
        return Err(ClockIdError::InvalidName);
    }
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte < 0x20 || byte == 0x7F {
            return Err(ClockIdError::InvalidName);
        }
        i += 1;
    }
    Ok(())
}

const fn is_ascii_ws(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0C)
}

const fn copy_clock_bytes(bytes: &[u8]) -> [u8; MAX_CLOCK_NAME_LEN] {
    let mut out = [0u8; MAX_CLOCK_NAME_LEN];
    let mut i = 0;
    while i < bytes.len() {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

/// Canonical identifier for an engine clock in `acacia_app::Time`.
///
/// Built-in clocks are [`ClockId::GAME`] (`"game"`, scaled gameplay time) and
/// [`ClockId::REAL`] (`"real"`, unscaled wall-frame time). Custom clocks such
/// as `"ui"` or `"cutscene"` use any non-empty UTF-8 name up to
/// [`MAX_CLOCK_NAME_LEN`] bytes.
#[derive(Clone, Copy)]
pub struct ClockId {
    bytes: [u8; MAX_CLOCK_NAME_LEN],
    len: u8,
}

impl ClockId {
    /// Scaled default gameplay clock (`"game"`).
    pub const GAME: Self = Self::from_static("game");

    /// Unscaled real-time clock (`"real"`). Always advances at `1.0x` and cannot
    /// be scaled or paused.
    pub const REAL: Self = Self::from_static("real");

    /// Construct a [`ClockId`] from a compile-time `&'static str` constant.
    ///
    /// Panics if the name is empty, exceeds [`MAX_CLOCK_NAME_LEN`] bytes, or
    /// fails validation.
    pub const fn from_static(name: &'static str) -> Self {
        let bytes = name.as_bytes();
        match validate_bytes(bytes) {
            Ok(()) => Self {
                bytes: copy_clock_bytes(bytes),
                len: bytes.len() as u8,
            },
            Err(ClockIdError::Empty) => panic!("clock name must not be empty"),
            Err(ClockIdError::TooLong { .. }) => panic!("clock name exceeds MAX_CLOCK_NAME_LEN"),
            Err(ClockIdError::InvalidName) => panic!("invalid clock name"),
        }
    }

    /// Parse and validate a [`ClockId`] from any string slice.
    pub fn new(name: impl AsRef<str>) -> Result<Self, ClockIdError> {
        let name = name.as_ref();
        validate_bytes(name.as_bytes())?;
        if name.trim() != name || name.chars().any(char::is_control) {
            return Err(ClockIdError::InvalidName);
        }
        let bytes = name.as_bytes();
        Ok(Self {
            bytes: copy_clock_bytes(bytes),
            len: bytes.len() as u8,
        })
    }

    /// Borrow the canonical clock name as a `&str`.
    #[inline]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).expect("ClockId invariant guarantees valid UTF-8")
    }

    /// Borrow the canonical clock name bytes.
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }

    /// Whether this clock is the built-in `"game"` clock.
    #[inline]
    pub fn is_game(&self) -> bool {
        self.as_bytes() == b"game"
    }

    /// Whether this clock is the built-in `"real"` clock.
    #[inline]
    pub fn is_real(&self) -> bool {
        self.as_bytes() == b"real"
    }
}

impl Default for ClockId {
    #[inline]
    fn default() -> Self {
        Self::GAME
    }
}

impl PartialEq for ClockId {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl Eq for ClockId {}

impl PartialOrd for ClockId {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ClockId {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl Hash for ClockId {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_bytes().hash(state);
    }
}

impl fmt::Debug for ClockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ClockId({:?})", self.as_str())
    }
}

impl fmt::Display for ClockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AsRef<str> for ClockId {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl FromStr for ClockId {
    type Err = ClockIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl TryFrom<&str> for ClockId {
    type Error = ClockIdError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl Serialize for ClockId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

struct ClockIdVisitor;

impl<'de> de::Visitor<'de> for ClockIdVisitor {
    type Value = ClockId;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a non-empty clock identifier string")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        ClockId::new(value).map_err(de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for ClockId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(ClockIdVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_match_expected_names() {
        assert_eq!(ClockId::GAME.as_str(), "game");
        assert!(ClockId::GAME.is_game());
        assert!(!ClockId::GAME.is_real());

        assert_eq!(ClockId::REAL.as_str(), "real");
        assert!(ClockId::REAL.is_real());
        assert!(!ClockId::REAL.is_game());
        assert_eq!(ClockId::default(), ClockId::GAME);
    }

    #[test]
    fn validates_names_and_bounds() {
        assert_eq!(ClockId::new(""), Err(ClockIdError::Empty));
        assert_eq!(ClockId::new(" ui"), Err(ClockIdError::InvalidName));
        assert_eq!(ClockId::new("ui "), Err(ClockIdError::InvalidName));
        assert_eq!(ClockId::new("a\0b"), Err(ClockIdError::InvalidName));
        let max = "a".repeat(MAX_CLOCK_NAME_LEN);
        assert_eq!(ClockId::new(&max).unwrap().as_str(), max);
        let over = "a".repeat(MAX_CLOCK_NAME_LEN + 1);
        assert_eq!(
            ClockId::new(&over),
            Err(ClockIdError::TooLong {
                len: MAX_CLOCK_NAME_LEN + 1
            })
        );
    }
}
