use crate::hash::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ControlId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub u32);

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
mod tests {
    use super::*;

    #[test]
    fn intern_returns_same_id_for_same_string() {
        let mut interner = ControlPathInterner::new();
        let id1 = interner.intern("gamepad/button/south");
        let id2 = interner.intern("gamepad/button/south");
        assert_eq!(id1, id2);
    }

    #[test]
    fn intern_returns_different_ids_for_different_strings() {
        let mut interner = ControlPathInterner::new();
        let id1 = interner.intern("gamepad/button/south");
        let id2 = interner.intern("gamepad/button/north");
        assert_ne!(id1, id2);
    }

    #[test]
    fn resolve_returns_correct_string() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("keyboard/key/space");
        assert_eq!(interner.resolve(id), Some("keyboard/key/space"));
    }

    #[test]
    fn lookup_returns_correct_id() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("mouse/button/left");
        assert_eq!(interner.lookup("mouse/button/left"), Some(id));
    }

    #[test]
    fn lookup_returns_none_for_unknown_string() {
        let interner = ControlPathInterner::new();
        assert_eq!(interner.lookup("does/not/exist"), None);
    }

    #[test]
    fn len_tracks_unique_entries() {
        let mut interner = ControlPathInterner::new();
        assert_eq!(interner.len(), 0);
        interner.intern("a");
        assert_eq!(interner.len(), 1);
        interner.intern("b");
        assert_eq!(interner.len(), 2);
        interner.intern("a");
        assert_eq!(interner.len(), 2);
    }
}
