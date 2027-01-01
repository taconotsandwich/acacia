use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

use serde::{Deserialize, Serialize};

use crate::snapshot::Zones;

/// Bitmask selecting which of the 32 named zone layers participate in a query
/// or zone contribution.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ZoneLayerMask(pub u32);

impl ZoneLayerMask {
    /// Empty mask (matches no layers).
    pub const NONE: Self = Self(0);
    /// Full mask (matches all 32 layers).
    pub const ALL: Self = Self(u32::MAX);
    /// Default layer mask (bit 0).
    pub const DEFAULT: Self = Self(1);

    /// Constructs a mask from raw layer bits.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Returns the raw 32-bit layer bitmask.
    pub const fn value(self) -> u32 {
        self.0
    }

    /// The index (`0..32`) of the zone layer named `name` in `zones`' layer
    /// names, or `None` when no layer has that name.
    pub fn name_to_layer(zones: &Zones, name: &str) -> Option<i32> {
        zones.layer_names().index_of(name).map(i32::from)
    }

    /// The name `zones` gives zone layer `layer`, or `None` when the layer is
    /// unnamed or outside `0..32`.
    pub fn layer_to_name(zones: &Zones, layer: i32) -> Option<String> {
        let layer = u8::try_from(layer).ok().filter(|layer| *layer < 32)?;
        zones.layer_names().get(layer).map(str::to_string)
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

    /// The mask of the zone layers `names` name in `zones`' layer names, or
    /// `None` when a name matches no layer.
    pub fn names_to_mask<I>(zones: &Zones, names: I) -> Option<Self>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut mask = 0_u32;
        for name in names {
            mask |= 1_u32 << zones.layer_names().index_of(name.as_ref())?;
        }
        Some(Self(mask))
    }
}

impl Default for ZoneLayerMask {
    fn default() -> Self {
        Self::NONE
    }
}

impl From<u32> for ZoneLayerMask {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<ZoneLayerMask> for u32 {
    fn from(mask: ZoneLayerMask) -> Self {
        mask.0
    }
}

impl BitOr for ZoneLayerMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> ZoneLayerMask {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for ZoneLayerMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for ZoneLayerMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> ZoneLayerMask {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for ZoneLayerMask {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for ZoneLayerMask {
    type Output = Self;

    fn not(self) -> ZoneLayerMask {
        Self(!self.0)
    }
}
