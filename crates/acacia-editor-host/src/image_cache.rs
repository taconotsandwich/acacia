//! A map of decoded images that holds at most a set number of bytes and lets
//! go of the least recently used ones past it.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

struct Held<V> {
    value: V,
    bytes: usize,
    last_used: u64,
}

pub(crate) struct ImageCache<K, V> {
    held: HashMap<K, Held<V>>,
    limit: usize,
    bytes: usize,
    uses: u64,
}

impl<K: Clone + Eq + Hash, V: Clone> ImageCache<K, V> {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            held: HashMap::new(),
            limit,
            bytes: 0,
            uses: 0,
        }
    }

    /// The value of `key`, which counts as a use of it.
    pub(crate) fn get<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let held = self.held.get_mut(key)?;
        self.uses += 1;
        held.last_used = self.uses;
        Some(held.value.clone())
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.held.len()
    }

    pub(crate) fn contains(&self, key: &K) -> bool {
        self.held.contains_key(key)
    }

    /// Hold `value`, whose pixels take `bytes`, and return the keys let go of
    /// to stay within the limit. The new value stays even where it is larger
    /// than the limit alone, since whoever made it is about to show it.
    pub(crate) fn insert(&mut self, key: K, value: V, bytes: usize) -> Vec<K> {
        self.uses += 1;
        let held = Held {
            value,
            bytes,
            last_used: self.uses,
        };
        self.bytes += bytes;
        if let Some(replaced) = self.held.insert(key, held) {
            self.bytes -= replaced.bytes;
        }
        let mut dropped = Vec::new();
        while self.bytes > self.limit && self.held.len() > 1 {
            let oldest = self
                .held
                .iter()
                .min_by_key(|(_, held)| held.last_used)
                .map(|(key, _)| key.clone())
                .expect("more than one image is held");
            self.remove(&oldest);
            dropped.push(oldest);
        }
        dropped
    }

    fn remove(&mut self, key: &K) {
        if let Some(removed) = self.held.remove(key) {
            self.bytes -= removed.bytes;
        }
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        self.held.retain(|key, _| keep(key));
        self.bytes = self.held.values().map(|held| held.bytes).sum();
    }

    pub(crate) fn clear(&mut self) {
        self.held.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
#[path = "tests/image_cache.rs"]
mod tests;
