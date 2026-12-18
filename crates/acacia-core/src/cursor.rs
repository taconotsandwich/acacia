/// How a window confines or locks the OS cursor.
///
/// The discriminant values match C# `Acacia.Engine.Window.CursorLockMode` and the C ABI
/// encoding (`0 = None`, `1 = Locked`, `2 = Confined`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorLockMode {
    #[default]
    None = 0,
    Locked = 1,
    Confined = 2,
}

impl CursorLockMode {
    /// Raw `u8` ABI encoding of this lock mode.
    #[inline]
    #[doc(hidden)]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Convert from a raw `u8`, returning `None` for unknown values.
    #[inline]
    #[doc(hidden)]
    pub const fn try_from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1 => Some(Self::Locked),
            2 => Some(Self::Confined),
            _ => None,
        }
    }

    /// Convert from a raw `u8`, defaulting unknown values to [`CursorLockMode::None`].
    #[inline]
    #[doc(hidden)]
    pub const fn from_u8(value: u8) -> Self {
        match Self::try_from_u8(value) {
            Some(mode) => mode,
            None => Self::None,
        }
    }
}

#[cfg(test)]
#[path = "tests/cursor/mod.rs"]
mod tests;
