use alloc::string::{String, ToString};

use crate::{Resource, World};
use acacia_derive::Component;

/// Bitmask layers for rendering/physics filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct Layers(pub u32);

impl Layers {
    pub const DEFAULT: Layers = Layers(1);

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

impl Default for Layers {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Project/runtime names for the 32 engine layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerNames {
    names: [Option<String>; 32],
}

impl LayerNames {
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

impl Default for LayerNames {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for LayerNames {}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionMatrices {
    #[cfg(feature = "dimension-3d")]
    pub matrix_3d: [u32; 32],
    #[cfg(feature = "dimension-2d")]
    pub matrix_2d: [u32; 32],
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Default for CollisionMatrices {
    fn default() -> Self {
        Self {
            #[cfg(feature = "dimension-3d")]
            matrix_3d: [u32::MAX; 32],
            #[cfg(feature = "dimension-2d")]
            matrix_2d: [u32::MAX; 32],
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Resource for CollisionMatrices {}

/// Human-readable name for an entity. Used by the editor and debug systems.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct Name(pub String);

impl Name {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn register(world: &mut World) -> acacia_core::ComponentTypeId {
        let id = world.register_clonable_component::<Self>("Name");
        assert!(
            world.component_registry().get(id).unwrap().clone_supported,
            "Name must be clonable from its first registration"
        );
        id
    }
}

impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A string tag for categorizing entities (e.g. "Player", "Enemy").
///
/// Unlike the zero-sized `component::Tag` marker, this stores an actual string
/// and is used by `acacia_find_entities_by_tag` for gameplay lookups.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct GameTag(pub String);

impl GameTag {
    pub fn new(tag: impl Into<String>) -> Self {
        Self(tag.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn register(world: &mut World) -> acacia_core::ComponentTypeId {
        let id = world.register_clonable_component::<Self>("GameTag");
        assert!(
            world.component_registry().get(id).unwrap().clone_supported,
            "GameTag must be clonable from its first registration"
        );
        id
    }
}

impl core::fmt::Display for GameTag {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
#[path = "tests/tags/mod.rs"]
mod tests;
