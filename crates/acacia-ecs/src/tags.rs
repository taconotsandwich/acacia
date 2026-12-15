use alloc::string::String;

use crate::World;
use acacia_derive::Component;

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
        world.register_component::<Self>("Name")
    }
}

impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

mod gameplay;
pub use gameplay::{TagError, TagId, TagMatch, TagQuery, TagQueryMode, TagRegistry, Tags};

#[cfg(test)]
#[path = "tests/tags/mod.rs"]
mod tests;
