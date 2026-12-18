use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The name of the role a material pass plays, which renderers draw passes
/// by. Tags are open: a package or project names its own beside the
/// built-in ones, and a renderer skips every pass whose tag it does not draw.
/// A pass with no tag carries the default, [`MaterialPassTag::OPAQUE`]: the
/// default forward pass.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MaterialPassTag(Cow<'static, str>);

impl MaterialPassTag {
    /// Opaque surfaces in the forward pass, with depth writes.
    pub const OPAQUE: Self = Self(Cow::Borrowed("opaque"));
    /// Blended surfaces, drawn after the opaque ones without depth writes.
    pub const TRANSPARENT: Self = Self(Cow::Borrowed("transparent"));
    /// Shadow-map casters.
    pub const SHADOW: Self = Self(Cow::Borrowed("shadow"));
    /// Depth-only passes.
    pub const DEPTH_ONLY: Self = Self(Cow::Borrowed("depth_only"));
    /// UI quads, drawn by UI paint without depth writes.
    pub const UI: Self = Self(Cow::Borrowed("ui"));
    /// The built-in tags. Every built-in renderer accepts all of them, so
    /// content tagged with them moves between renderers unchanged.
    pub const BUILT_IN: [Self; 5] = [
        Self::OPAQUE,
        Self::TRANSPARENT,
        Self::SHADOW,
        Self::DEPTH_ONLY,
        Self::UI,
    ];

    /// A tag by name. The material shader compiler accepts only names that
    /// are identifiers.
    pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the tag is one of [`MaterialPassTag::BUILT_IN`].
    pub fn is_built_in(&self) -> bool {
        Self::BUILT_IN.contains(self)
    }

    /// Whether a pass with this tag writes depth unless it says otherwise:
    /// every tag but [`MaterialPassTag::TRANSPARENT`] and [`MaterialPassTag::UI`].
    pub fn default_depth_write(&self) -> bool {
        *self != Self::TRANSPARENT && *self != Self::UI
    }
}

impl Default for MaterialPassTag {
    fn default() -> Self {
        Self::OPAQUE
    }
}

impl fmt::Display for MaterialPassTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
