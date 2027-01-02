use crate::Resource;
use acacia_derive::Component;
use alloc::string::{String, ToString};

/// Bitmask layers for rendering filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct RenderLayers(pub u32);

impl RenderLayers {
    pub const DEFAULT: RenderLayers = RenderLayers(1);

    pub fn contains(&self, layer: u32) -> bool {
        assert!(layer < 32, "layer must be 0..=31");
        self.0 & (1 << layer) != 0
    }

    pub fn add(&mut self, layer: u32) {
        assert!(layer < 32, "layer must be 0..=31");
        self.0 |= 1 << layer;
    }

    pub fn remove(&mut self, layer: u32) {
        assert!(layer < 32, "layer must be 0..=31");
        self.0 &= !(1 << layer);
    }

    pub fn intersects(&self, mask: u32) -> bool {
        self.0 & mask != 0
    }
}

impl Default for RenderLayers {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Project/runtime names for the 32 engine layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedLayers {
    names: [Option<String>; 32],
}

impl NamedLayers {
    pub fn new() -> Self {
        let mut names: [Option<String>; 32] = core::array::from_fn(|_| None);
        names[0] = Some("Default".to_string());
        Self { names }
    }

    pub fn from_names(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut layer_names = Self::new();
        for (index, name) in names.into_iter().take(32).enumerate() {
            layer_names.set(index as u8, name);
        }
        layer_names
    }

    pub fn from_csv(csv: &str) -> Self {
        Self::from_names(csv.split(',').map(str::trim))
    }

    pub fn set(&mut self, layer: u8, name: impl Into<String>) {
        let layer = layer as usize;
        assert!(layer < 32, "layer must be 0..=31");
        let name = name.into();
        self.names[layer] = (!name.is_empty()).then_some(name);
    }

    pub fn get(&self, layer: u8) -> Option<&str> {
        self.names.get(layer as usize).and_then(Option::as_deref)
    }

    pub fn index_of(&self, name: &str) -> Option<u8> {
        self.names
            .iter()
            .position(|candidate| candidate.as_deref() == Some(name))
            .map(|index| index as u8)
    }

    pub fn iter(&self) -> impl Iterator<Item = Option<&str>> {
        self.names.iter().map(Option::as_deref)
    }
}

impl Default for NamedLayers {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! layer_namespace {
    ($name:ident) => {
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name(pub NamedLayers);
        impl Resource for $name {}
        impl core::ops::Deref for $name {
            type Target = NamedLayers;
            fn deref(&self) -> &NamedLayers {
                &self.0
            }
        }
        impl core::ops::DerefMut for $name {
            fn deref_mut(&mut self) -> &mut NamedLayers {
                &mut self.0
            }
        }
        impl $name {
            pub fn from_csv(csv: &str) -> Self {
                Self(NamedLayers::from_csv(csv))
            }
        }
    };
}
layer_namespace!(RenderLayerNames);
layer_namespace!(PhysicsLayerNames);
layer_namespace!(ZoneLayerNames);

/// Bitmask selecting which of the 32 physics collision layers participate in a
/// physics query, or which layers a collider is in and collides with. The
/// default is [`Self::NONE`].
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct PhysicsLayerMask(pub u32);

impl PhysicsLayerMask {
    /// Empty mask (matches no layers).
    pub const NONE: Self = Self(0);
    /// Full mask (matches all 32 layers).
    pub const ALL: Self = Self(u32::MAX);
    /// Default layer mask (bit 0).
    pub const DEFAULT: Self = Self(1);

    /// Construct a layer mask from raw layer bits.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Return the raw 32-bit layer bitmask.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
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

    /// The index (`0..32`) of the physics layer `names` calls `name`, or
    /// `None` when no layer has that name.
    pub fn name_to_layer(names: &PhysicsLayerNames, name: &str) -> Option<i32> {
        names.index_of(name).map(i32::from)
    }

    /// The name of physics layer `layer` in `names`, or `None` when the layer
    /// is unnamed or outside `0..32`.
    pub fn layer_to_name(names: &PhysicsLayerNames, layer: i32) -> Option<String> {
        names.get(u8::try_from(layer).ok()?).map(str::to_string)
    }

    /// The mask of the physics layers `names` calls one of `wanted`, or `None`
    /// when a name matches no layer.
    pub fn names_to_mask<I>(names: &PhysicsLayerNames, wanted: I) -> Option<Self>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut mask = 0_u32;
        for name in wanted {
            mask |= 1_u32 << names.index_of(name.as_ref())?;
        }
        Some(Self(mask))
    }
}

impl From<u32> for PhysicsLayerMask {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<PhysicsLayerMask> for u32 {
    fn from(mask: PhysicsLayerMask) -> Self {
        mask.0
    }
}

impl core::ops::BitOr for PhysicsLayerMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl core::ops::BitOrAssign for PhysicsLayerMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl core::ops::BitAnd for PhysicsLayerMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl core::ops::BitAndAssign for PhysicsLayerMask {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl core::ops::Not for PhysicsLayerMask {
    type Output = Self;

    fn not(self) -> Self {
        Self(!self.0)
    }
}

/// The layers a collider is in and the layers it collides with. Two
/// colliders touch when each one's mask holds a layer the other is in. The
/// default is in layer 0 and collides with every layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct CollisionFilter {
    pub membership: PhysicsLayerMask,
    pub mask: PhysicsLayerMask,
}
impl Default for CollisionFilter {
    fn default() -> Self {
        Self {
            membership: PhysicsLayerMask::DEFAULT,
            mask: PhysicsLayerMask::ALL,
        }
    }
}
impl CollisionFilter {
    /// A filter in the layers of `membership` that collides with the layers
    /// of `mask`.
    pub fn new(membership: impl Into<PhysicsLayerMask>, mask: impl Into<PhysicsLayerMask>) -> Self {
        Self {
            membership: membership.into(),
            mask: mask.into(),
        }
    }

    /// This filter in the layers of `membership` instead.
    #[must_use]
    pub fn with_membership(mut self, membership: impl Into<PhysicsLayerMask>) -> Self {
        self.membership = membership.into();
        self
    }

    /// This filter colliding with the layers of `mask` instead.
    #[must_use]
    pub fn with_mask(mut self, mask: impl Into<PhysicsLayerMask>) -> Self {
        self.mask = mask.into();
        self
    }

    pub const fn allows(self, other: Self) -> bool {
        self.membership.0 & other.mask.0 != 0 && other.membership.0 & self.mask.0 != 0
    }
    pub(crate) const fn matches_query(self, mask: PhysicsLayerMask) -> bool {
        self.membership.0 & mask.0 != 0
    }
}

#[cfg(test)]
#[path = "tests/layers.rs"]
mod tests;

#[cfg(kani)]
#[path = "proofs/layers.rs"]
mod proofs;
