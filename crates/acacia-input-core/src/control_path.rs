use crate::hash::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ControlId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionId(pub u64);

impl ActionId {
    pub fn from_key(key: &str) -> Self {
        Self(xxhash_rust::xxh64::xxh64(key.as_bytes(), 0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MapId(pub u64);

impl MapId {
    pub fn from_key(key: &str) -> Self {
        Self(xxhash_rust::xxh64::xxh64(key.as_bytes(), 0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InputDeviceId(pub u32);

/// A player reading input. The default handle names no user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct InputUser {
    index_plus_one: u32,
}

impl InputUser {
    /// The handle of the user at `index`; it names a live user only while
    /// that user exists.
    pub const fn from_index(index: u32) -> Option<Self> {
        match index.checked_add(1) {
            Some(index_plus_one) => Some(Self { index_plus_one }),
            None => None,
        }
    }

    pub fn index(self) -> Option<u32> {
        self.index_plus_one.checked_sub(1)
    }

    pub fn is_primary(self) -> bool {
        self.index() == Some(0)
    }
}

#[derive(Clone)]
pub struct ControlPathInterner {
    map: HashMap<String, u32>,
    strings: Vec<String>,
}

impl ControlPathInterner {
    pub fn new() -> Self {
        Self {
            map: HashMap::default(),
            strings: Vec::new(),
        }
    }

    pub fn intern(&mut self, path: &str) -> u32 {
        if let Some(&id) = self.map.get(path) {
            return id;
        }
        let id = self.strings.len() as u32;
        let owned = path.to_string();
        self.strings.push(owned.clone());
        self.map.insert(owned, id);
        id
    }

    pub fn resolve(&self, id: u32) -> Option<&str> {
        self.strings.get(id as usize).map(|s| s.as_str())
    }

    pub fn lookup(&self, path: &str) -> Option<u32> {
        self.map.get(path).copied()
    }

    pub fn len(&self) -> usize {
        self.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }
}

impl Default for ControlPathInterner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/control_path/mod.rs"]
mod tests;
