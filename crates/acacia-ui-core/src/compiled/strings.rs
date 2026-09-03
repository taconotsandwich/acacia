//! The one string table a compiled document owns.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// A string in a compiled document's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CompiledStringId(u32);

impl CompiledStringId {
    /// The id at `index`.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// This id's index into the table.
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Every string a compiled document refers to, stored once.
///
/// Tags, attribute names and values, class names, selectors, and authored text
/// all live here, so a document that repeats a class name a thousand times
/// carries it once and every reference is a `u32`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CompiledStrings {
    entries: Vec<String>,
}

impl CompiledStrings {
    /// The string `id` names, or `None` when the id is out of range.
    pub fn get(&self, id: CompiledStringId) -> Option<&str> {
        self.entries.get(id.index() as usize).map(String::as_str)
    }

    /// How many strings the table holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `id` names a string in this table.
    pub fn contains(&self, id: CompiledStringId) -> bool {
        (id.index() as usize) < self.entries.len()
    }
}

/// Builds a string table, giving equal strings one id.
#[derive(Debug, Default)]
pub struct CompiledStringsBuilder {
    entries: Vec<String>,
    index: HashMap<String, CompiledStringId>,
}

impl CompiledStringsBuilder {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// The id of `text`, adding it to the table when it is new.
    pub fn intern(&mut self, text: &str) -> CompiledStringId {
        if let Some(id) = self.index.get(text) {
            return *id;
        }
        let id = CompiledStringId::new(self.entries.len() as u32);
        self.entries.push(text.to_owned());
        self.index.insert(text.to_owned(), id);
        id
    }

    /// The string `id` names, or `None` when it is not from this table.
    pub fn get(&self, id: CompiledStringId) -> Option<&str> {
        self.entries.get(id.index() as usize).map(String::as_str)
    }

    /// The finished table.
    pub fn finish(self) -> CompiledStrings {
        CompiledStrings {
            entries: self.entries,
        }
    }
}
