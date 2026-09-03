//! The value types of the outline longhands.

use serde::{Deserialize, Serialize};

/// CSS `outline-style`: how an outline is drawn, and whether it is drawn.
///
/// The initial value is `none`, which is also what makes `outline-width` a used
/// zero: an outline nobody asked for takes no ink and no space. CSS names five
/// more styles (`double`, `groove`, `ridge`, `inset`, `outset`); they are absent
/// rather than aliased, so an author who writes one is told the value was not
/// understood instead of quietly getting a solid line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutlineStyle {
    /// No outline is drawn, whatever `outline-width` says.
    #[default]
    None,
    /// One unbroken line all the way round.
    Solid,
    /// A run of square dots.
    Dotted,
    /// A run of dashes.
    Dashed,
}

impl OutlineStyle {
    /// Whether an outline in this style takes ink.
    pub const fn draws(self) -> bool {
        !matches!(self, Self::None)
    }
}
