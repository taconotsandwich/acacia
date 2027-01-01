//! A brain's graph-private working memory, keyed by typed names.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

#[cfg(test)]
#[path = "tests/blackboard.rs"]
mod tests;

/// The name and type of one [`Blackboard`] entry. Declare a key the code knows
/// once, as a `const`, so every leaf that reads or writes the entry agrees on
/// both; a key whose name comes from data borrows that text.
pub struct BlackboardKey<'a, T> {
    name: &'a str,
    marker: PhantomData<fn() -> T>,
}

impl<'a, T> BlackboardKey<'a, T> {
    /// A key for the entry named `name`.
    ///
    /// # Panics
    ///
    /// When `name` is empty or only whitespace; in a `const` the build fails instead.
    pub const fn new(name: &'a str) -> Self {
        assert!(has_visible_text(name), "a blackboard key needs a name");
        Self {
            name,
            marker: PhantomData,
        }
    }

    /// The entry's name.
    pub const fn name(&self) -> &'a str {
        self.name
    }
}

impl<T> Clone for BlackboardKey<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for BlackboardKey<'_, T> {}

impl<T> fmt::Debug for BlackboardKey<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("BlackboardKey").field(&self.name).finish()
    }
}

const fn has_visible_text(name: &str) -> bool {
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_whitespace() {
            return true;
        }
        index += 1;
    }
    false
}

/// A small typed store shared by the leaves and tasks of one brain, for
/// working memory no other system reads: a chosen target, a timer, a path
/// index. Data other systems observe belongs in a component.
///
/// An entry is stored under its key's name. Reading it with a key of another
/// type finds nothing, as the managed blackboard does.
#[derive(Default)]
pub struct Blackboard {
    values: BTreeMap<String, Box<dyn Any + Send + Sync>>,
}

impl Blackboard {
    /// How many entries are stored.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether no entry is stored.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Store `value` under `key`, replacing any entry of that name.
    pub fn set<T: Send + Sync + 'static>(&mut self, key: BlackboardKey<'_, T>, value: T) {
        match self.values.get_mut(key.name) {
            Some(entry) => *entry = Box::new(value),
            None => {
                self.values.insert(key.name.to_string(), Box::new(value));
            }
        }
    }

    /// The entry under `key`, when one of the key's type is stored.
    pub fn get<T: 'static>(&self, key: BlackboardKey<'_, T>) -> Option<&T> {
        self.values.get(key.name).and_then(|value| value.downcast_ref())
    }

    /// The entry under `key` to change in place, when one of the key's type is stored.
    pub fn get_mut<T: 'static>(&mut self, key: BlackboardKey<'_, T>) -> Option<&mut T> {
        self.values.get_mut(key.name).and_then(|value| value.downcast_mut())
    }

    /// A copy of the entry under `key`, or `fallback` when none of the key's type is stored.
    pub fn get_or_default<T: Clone + 'static>(&self, key: BlackboardKey<'_, T>, fallback: T) -> T {
        self.get(key).cloned().unwrap_or(fallback)
    }

    /// Whether an entry of any type is stored under `key`'s name.
    pub fn has<T>(&self, key: BlackboardKey<'_, T>) -> bool {
        self.values.contains_key(key.name)
    }

    /// Remove the entry under `key`'s name; whether there was one.
    pub fn remove<T>(&mut self, key: BlackboardKey<'_, T>) -> bool {
        self.values.remove(key.name).is_some()
    }

    /// Remove every entry.
    pub fn clear(&mut self) {
        self.values.clear();
    }
}

impl fmt::Debug for Blackboard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_set().entries(self.values.keys()).finish()
    }
}
