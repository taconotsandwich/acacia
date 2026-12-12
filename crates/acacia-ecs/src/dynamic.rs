use acacia_core::__private::collections::HashMap;
use alloc::string::String;

use acacia_binary::Table;
#[cfg(test)]
use acacia_binary::Value;
use serde::Deserialize;
#[cfg(feature = "authoring")]
use serde::Serialize;

/// Generic storage for component data that doesn't have a typed Rust representation.
/// Each component's data is stored as a format-neutral table keyed by component name.
#[derive(Debug, Clone, Deserialize, Default, crate::Component)]
#[cfg_attr(feature = "authoring", derive(Serialize))]
pub struct DynamicComponents {
    data: HashMap<String, Table>,
}

impl DynamicComponents {
    pub fn register(world: &mut crate::World) -> acacia_core::ComponentTypeId {
        let id = world.register_clonable_component::<Self>("DynamicComponents");
        assert!(
            world.component_registry().get(id).unwrap().clone_behavior == acacia_core::CloneBehavior::Copy,
            "DynamicComponents must be clonable from its first registration"
        );
        id
    }

    /// Check if a component with the given name is stored.
    pub fn has(&self, name: &str) -> bool {
        self.data.contains_key(name)
    }

    /// Get the value table for a component by name.
    pub fn get(&self, name: &str) -> Option<&Table> {
        self.data.get(name)
    }

    /// Get a mutable reference to a component's value table.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Table> {
        self.data.get_mut(name)
    }

    /// Set (insert or replace) a component's data.
    pub fn set(&mut self, name: String, table: Table) {
        self.data.insert(name, table);
    }

    /// Remove a component by name. Returns the removed data if present.
    pub fn remove(&mut self, name: &str) -> Option<Table> {
        self.data.remove(name)
    }

    /// Return an iterator over all stored component names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.data.keys().map(|s| s.as_str())
    }
}

#[cfg(test)]
#[path = "tests/dynamic/mod.rs"]
mod tests;
