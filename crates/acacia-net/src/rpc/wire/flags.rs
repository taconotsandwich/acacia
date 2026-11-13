//! A C# `[Flags]` enum on the wire: any combination of its members' bits,
//! sent as the varint u32 of the bits. A reader rejects a value with a bit no
//! member has, as the C# codec does.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::ops::{BitOr, BitOrAssign};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{NetWire, OptionElement, VecElement, WireShape};

/// A fieldless enum that `#[derive(NetWire)]` with `#[net_wire(flags)]`
/// names as a C# `[Flags]` enum. An RPC sends a combination of its members
/// as [`Flags`].
pub trait NetFlags: Copy + 'static {
    /// How the RPC signature names the enum: `flags<Name=value,...>`,
    /// sorted by value.
    const SIGNATURE: &'static str;
    /// Every member's bits together.
    const MASK: u32;
    /// The enum's name, for errors.
    const NAME: &'static str;
    /// Every member, in declaration order.
    const MEMBERS: &'static [Self];

    /// The member's bits.
    fn bits(self) -> u32;
}

/// A combination of the members of the [`NetFlags`] enum `T`, as a C#
/// `[Flags]` value holds one.
pub struct Flags<T>(u32, PhantomData<fn() -> T>);

impl<T: NetFlags> Flags<T> {
    /// No member set.
    pub const fn empty() -> Self {
        Self(0, PhantomData)
    }

    /// The combination with `bits`, or None when a bit belongs to no member.
    pub const fn from_bits(bits: u32) -> Option<Self> {
        if bits & !T::MASK == 0 {
            Some(Self(bits, PhantomData))
        } else {
            None
        }
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether every bit of `member` is set.
    pub fn contains(self, member: T) -> bool {
        self.0 & member.bits() == member.bits()
    }

    pub fn insert(&mut self, member: T) {
        self.0 |= member.bits();
    }

    pub fn remove(&mut self, member: T) {
        self.0 &= !member.bits();
    }
}

impl<T: NetFlags> From<T> for Flags<T> {
    fn from(member: T) -> Self {
        Self(member.bits(), PhantomData)
    }
}

impl<T: NetFlags> BitOr<T> for Flags<T> {
    type Output = Self;

    fn bitor(self, member: T) -> Self {
        Self(self.0 | member.bits(), PhantomData)
    }
}

impl<T: NetFlags> BitOr for Flags<T> {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0, PhantomData)
    }
}

impl<T: NetFlags> BitOrAssign<T> for Flags<T> {
    fn bitor_assign(&mut self, member: T) {
        self.insert(member);
    }
}

impl<T> Clone for Flags<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Flags<T> {}

impl<T> PartialEq for Flags<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for Flags<T> {}

impl<T> Hash for Flags<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T> Default for Flags<T> {
    fn default() -> Self {
        Self(0, PhantomData)
    }
}

impl<T: NetFlags> fmt::Debug for Flags<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}({:#x})", T::NAME, self.0)
    }
}

impl<T: NetFlags> Serialize for Flags<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.0)
    }
}

impl<'de, T: NetFlags> Deserialize<'de> for Flags<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = u32::deserialize(deserializer)?;
        Self::from_bits(raw).ok_or_else(|| {
            D::Error::custom(format_args!(
                "received undefined value {raw} for flags enum '{}'",
                T::NAME
            ))
        })
    }
}

impl<T: NetFlags> NetWire for Flags<T> {
    fn shape() -> WireShape {
        WireShape::Text(T::SIGNATURE)
    }
}

impl<T: NetFlags> VecElement for Flags<T> {}

impl<T: NetFlags> OptionElement for Flags<T> {
    type Value = Self;
}
