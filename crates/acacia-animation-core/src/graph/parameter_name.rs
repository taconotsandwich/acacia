//! The one store of animation parameter names.
//!
//! A parameter handle names its parameter, and the animator resolves that name
//! in the graph it runs. So that a write or a read does not hash the name each
//! time, the name is interned here once and the handle, the queued write and
//! the C ABI carry the number this store handed out. Identity is per process
//! and is never serialized: a graph stores the names its author wrote.

use std::collections::HashMap;
use std::sync::{LazyLock, PoisonError, RwLock};

static NAMES: LazyLock<RwLock<HashMap<String, u32>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

/// An interned animation parameter name: equal names give equal values, and
/// different names give different ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnimationParameterName(u32);

impl AnimationParameterName {
    /// The value `name` is known by, assigning one the first time the name is
    /// seen. Values start at one, so a zeroed C ABI field names nothing.
    pub fn new(name: &str) -> Self {
        if let Some(raw) = NAMES.read().unwrap_or_else(PoisonError::into_inner).get(name) {
            return Self(*raw);
        }
        let mut names = NAMES.write().unwrap_or_else(PoisonError::into_inner);
        let next = names.len() as u32 + 1;
        Self(*names.entry(name.to_owned()).or_insert(next))
    }

    /// The name a number from [`Self::raw`] stands for. A number this store
    /// never handed out names no parameter of any graph.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The number that crosses the C ABI.
    pub const fn raw(self) -> u32 {
        self.0
    }
}
