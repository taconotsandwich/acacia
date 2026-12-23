use alloc::string::{String, ToString};
use core::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

use acacia_ecs::layers::NamedLayers;
use serde::{Deserialize, Serialize};

use crate::RenderLayerSettings;

/// Bitmask selecting which of the 32 render layers a camera sees, or which
/// layers a renderer, decal or gizmo is on. The project's
/// [`RenderLayerSettings`] name the layers.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RenderLayerMask(pub u32);

impl RenderLayerMask {
    /// Empty mask (matches no layers).
    pub const NONE: Self = Self(0);
    /// Full mask (matches all 32 layers).
    pub const ALL: Self = Self(u32::MAX);
    /// Default layer mask (bit 0).
    pub const DEFAULT: Self = Self(1);

    /// Constructs a mask from raw layer bits.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Returns the raw 32-bit layer bitmask.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }

    /// The index (`0..32`) of the render layer named `name` in `settings`, or
    /// `None` when no layer has that name.
    pub fn name_to_layer(settings: &RenderLayerSettings, name: &str) -> Option<i32> {
        layer_names(settings).index_of(name).map(i32::from)
    }

    /// The name `settings` gives render layer `layer`, or `None` when the
    /// layer is unnamed or outside `0..32`.
    pub fn layer_to_name(settings: &RenderLayerSettings, layer: i32) -> Option<String> {
        let layer = u8::try_from(layer).ok().filter(|layer| *layer < 32)?;
        layer_names(settings).get(layer).map(str::to_string)
    }

    /// The mask with only `layer` (`0..32`) set, or `None` when `layer` is
    /// outside `0..32`.
    #[must_use]
    pub const fn get_mask(layer: i32) -> Option<Self> {
        match layer {
            0..32 => Some(Self(1_u32 << layer)),
            _ => None,
        }
    }

    /// The mask of the render layers `names` name in `settings`, or `None`
    /// when a name matches no layer.
    pub fn names_to_mask<I>(settings: &RenderLayerSettings, names: I) -> Option<Self>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let names_by_layer = layer_names(settings);
        let mut mask = 0_u32;
        for name in names {
            mask |= 1_u32 << names_by_layer.index_of(name.as_ref())?;
        }
        Some(Self(mask))
    }
}

fn layer_names(settings: &RenderLayerSettings) -> NamedLayers {
    NamedLayers::from_csv(settings.layer_names())
}

impl Default for RenderLayerMask {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<u32> for RenderLayerMask {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<RenderLayerMask> for u32 {
    fn from(mask: RenderLayerMask) -> Self {
        mask.0
    }
}

impl BitOr for RenderLayerMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for RenderLayerMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for RenderLayerMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for RenderLayerMask {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for RenderLayerMask {
    type Output = Self;

    fn not(self) -> Self {
        Self(!self.0)
    }
}

#[cfg(test)]
#[path = "tests/render_layer_mask.rs"]
mod tests;
