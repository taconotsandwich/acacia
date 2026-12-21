use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

use acacia_ecs::World;
use acacia_ecs::layers::ZoneLayerNames;
use serde::{Deserialize, Serialize};

use crate::{ZoneError, ZoneErrorCode};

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

    /// Looks up the index (`0..32`) of a zone layer by name, or `-1` if absent.
    pub(crate) fn name_to_layer(world: &World, name: &str) -> Result<i32, ZoneError> {
        if name.trim().is_empty() {
            return Err(ZoneError::new(
                ZoneErrorCode::InvalidValue,
                "zone layer name must not be blank",
            ));
        }
        let found = match world.get_resource::<ZoneLayerNames>() {
            Some(names) => names.index_of(name),
            None => ZoneLayerNames::default().index_of(name),
        };
        Ok(found.map_or(-1, i32::from))
    }

    /// Returns the configured name for zone layer `layer` (`0..32`), or `None`
    /// if unnamed.
    pub(crate) fn layer_to_name(world: &World, layer: i32) -> Result<Option<String>, ZoneError> {
        validate_layer_index(layer)?;
        let name = match world.get_resource::<ZoneLayerNames>() {
            Some(names) => names.get(layer as u8).map(str::to_string),
            None => ZoneLayerNames::default().get(layer as u8).map(str::to_string),
        };
        Ok(name)
    }

    /// Returns a bitmask with only `layer` (`0..32`) enabled.
    pub fn get_mask(layer: i32) -> Result<Self, ZoneError> {
        validate_layer_index(layer)?;
        Ok(Self(1_u32 << layer))
    }

    /// Resolves a list of zone layer names into a combined bitmask.
    pub(crate) fn names_to_mask<I>(world: &World, names: I) -> Result<Self, ZoneError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut mask = 0_u32;
        for name in names {
            let name = name.as_ref();
            let index = Self::name_to_layer(world, name)?;
            if index < 0 {
                return Err(ZoneError::new(
                    ZoneErrorCode::InvalidValue,
                    format!("unknown zone layer '{name}'"),
                ));
            }
            mask |= 1_u32 << index;
        }
        Ok(Self(mask))
    }
}

fn validate_layer_index(layer: i32) -> Result<(), ZoneError> {
    if !(0..32).contains(&layer) {
        return Err(ZoneError::new(
            ZoneErrorCode::InvalidValue,
            format!("zone layer index {layer} must be in 0..32"),
        ));
    }
    Ok(())
}

impl Default for ZoneLayerMask {
    fn default() -> Self {
        Self::DEFAULT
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
