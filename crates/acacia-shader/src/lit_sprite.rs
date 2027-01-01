//! The names under which a custom sprite shader draws into the lit 2D
//! targets, shared by the compiler that writes the entry points and the
//! renderer that picks one.

/// Which fragments of a sprite pass draw something, and so give the 2D
/// lights their normal and sort layer. The blend mode of the pass decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LitSpriteCoverage {
    /// Each fragment replaces what is beneath it.
    Every,
    /// The color is weighted with its alpha, so one without alpha draws
    /// nothing.
    Alpha,
    /// The color is added as it is, so one without alpha still draws unless
    /// it is black.
    Premultiplied,
}

impl LitSpriteCoverage {
    pub const ALL: [Self; 3] = [Self::Every, Self::Alpha, Self::Premultiplied];

    /// The fragment entry point that draws what `entry` draws, with the
    /// sprite's normal and sort layer beside it.
    pub fn entry_point(self, entry: &str) -> String {
        let coverage = match self {
            Self::Every => "every",
            Self::Alpha => "alpha",
            Self::Premultiplied => "premultiplied",
        };
        format!("acacia_lit_{coverage}_{entry}")
    }
}
