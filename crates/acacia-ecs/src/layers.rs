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

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CollisionFilter {
    pub membership: u32,
    pub mask: u32,
}
impl Default for CollisionFilter {
    fn default() -> Self {
        Self {
            membership: 1,
            mask: u32::MAX,
        }
    }
}
impl CollisionFilter {
    pub const fn allows(self, other: Self) -> bool {
        self.membership & other.mask != 0 && other.membership & self.mask != 0
    }
    #[doc(hidden)]
    pub const fn matches_query(self, mask: u32) -> bool {
        self.membership & mask != 0
    }
}

#[cfg(test)]
#[path = "tests/layers.rs"]
mod tests;

#[cfg(kani)]
#[path = "proofs/layers.rs"]
mod proofs;
