//! Shared-mutability primitives for the asset registry.
//!
//! Every `AssetServer` method takes `&self` -- the server is a resource many
//! systems touch in one frame and never gets exclusive access -- so its maps
//! and queues have to be writable through a shared reference. Two
//! implementations sit behind one deliberately narrow API:
//!
//! * `concurrent-registry` selects `dashmap` and `flume`: sharded maps and an
//!   MPMC queue, so two threads touching different assets never contend.
//! * Without it, a `parking_lot` lock around a `HashMap` / `VecDeque`. Both
//!   crates leave the dependency graph and the server keeps its semantics.
//!
//! The API is narrow on purpose. `get` returns a **clone**, never a guard, and
//! `snapshot` copies the map out rather than lending an iterator, so no lock
//! taken here can outlive the call that took it. That matters because the
//! server re-enters itself constantly from inside a lookup result --
//! `update_eviction_pool` walks the handles and asks `priority_for_eviction`
//! about each one, `load` reads `load_records` while deciding what to do with a
//! handle it just found. Under `dashmap` those are safe because the maps are
//! independent; under a single lock per map they would be safe only by
//! inspection. Returning owned values makes them safe by construction, and the
//! values are all cheap to copy: `UntypedHandle` is two `Arc`s, `PriorityTier`
//! is a `Copy` enum, `AssetLoadRecord` is two `Option<String>`s read once per
//! type mismatch.

use alloc::vec::Vec;
use core::hash::Hash;

// ---------------------------------------------------------------------------
// AssetMap
// ---------------------------------------------------------------------------

/// A map from asset id to registry state, writable through `&self`.
pub(crate) struct AssetMap<K, V> {
    #[cfg(feature = "concurrent-registry")]
    inner: dashmap::DashMap<K, V>,
    #[cfg(not(feature = "concurrent-registry"))]
    inner: acacia_core::__private::sync::RwLock<std::collections::HashMap<K, V>>,
}

impl<K, V> AssetMap<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(feature = "concurrent-registry")]
            inner: dashmap::DashMap::new(),
            #[cfg(not(feature = "concurrent-registry"))]
            inner: acacia_core::__private::sync::RwLock::new(std::collections::HashMap::new()),
        }
    }

    /// The value stored under `key`, cloned out. Holds no lock on return, so
    /// the caller may re-enter the server with the result in hand.
    pub(crate) fn get(&self, key: &K) -> Option<V> {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner.get(key).map(|entry| entry.value().clone())
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner.read().get(key).cloned()
        }
    }

    pub(crate) fn insert(&self, key: K, value: V) {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner.insert(key, value);
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner.write().insert(key, value);
        }
    }

    /// Remove `key`, reporting whether anything was there.
    pub(crate) fn remove(&self, key: &K) -> bool {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner.remove(key).is_some()
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner.write().remove(key).is_some()
        }
    }

    /// Test eligibility and remove without releasing the registry lock between them.
    pub(crate) fn remove_if(&self, key: &K, predicate: impl FnOnce(&V) -> bool) -> bool {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner
                .remove_if(key, |_, value| predicate(value))
                .is_some()
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            let mut entries = self.inner.write();
            if entries.get(key).is_some_and(predicate) {
                entries.remove(key);
                true
            } else {
                false
            }
        }
    }

    /// Return the value under `key`, inserting what `make` produces if the key
    /// is vacant. The second element reports whether the insert happened.
    ///
    /// Atomic: the check and the insert share one lock, so two threads racing
    /// on the same id cannot both be told they inserted. `make` runs while
    /// that lock is held and must not touch this map.
    pub(crate) fn get_or_insert_with(&self, key: K, make: impl FnOnce() -> V) -> (V, bool) {
        #[cfg(feature = "concurrent-registry")]
        {
            match self.inner.entry(key) {
                dashmap::mapref::entry::Entry::Occupied(occupied) => {
                    (occupied.get().clone(), false)
                }
                dashmap::mapref::entry::Entry::Vacant(vacant) => {
                    let value = make();
                    vacant.insert(value.clone());
                    (value, true)
                }
            }
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            let mut guard = self.inner.write();
            match guard.get(&key) {
                Some(existing) => (existing.clone(), false),
                None => {
                    let value = make();
                    guard.insert(key, value.clone());
                    (value, true)
                }
            }
        }
    }

    /// Every entry, copied out. A snapshot rather than an iterator because
    /// callers walk it while calling back into the server.
    pub(crate) fn snapshot(&self) -> Vec<(K, V)> {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner
                .iter()
                .map(|entry| (entry.key().clone(), entry.value().clone()))
                .collect()
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner
                .read()
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        }
    }
}

// ---------------------------------------------------------------------------
// Queue
// ---------------------------------------------------------------------------

/// Producer half of the registry's work queue. Cloned into provider-backed
/// load tasks, so it must outlive the server call that spawned them.
pub(crate) struct QueueSender<T> {
    #[cfg(feature = "concurrent-registry")]
    inner: flume::Sender<T>,
    #[cfg(not(feature = "concurrent-registry"))]
    inner: alloc::sync::Arc<acacia_core::__private::sync::Mutex<alloc::collections::VecDeque<T>>>,
}

impl<T> Clone for QueueSender<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> QueueSender<T> {
    /// Enqueue a value. Infallible by construction: the receiver is owned by
    /// the server, which outlives every sender clone, so there is no
    /// disconnected case for a caller to handle.
    pub(crate) fn send(&self, value: T) {
        #[cfg(feature = "concurrent-registry")]
        {
            let _ = self.inner.send(value);
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner.lock().push_back(value);
        }
    }
}

/// Consumer half, drained by the server on the main thread.
pub(crate) struct QueueReceiver<T> {
    #[cfg(feature = "concurrent-registry")]
    inner: flume::Receiver<T>,
    #[cfg(not(feature = "concurrent-registry"))]
    inner: alloc::sync::Arc<acacia_core::__private::sync::Mutex<alloc::collections::VecDeque<T>>>,
}

impl<T> QueueReceiver<T> {
    /// Take the next queued value, or `None` when the queue is empty.
    pub(crate) fn try_recv(&self) -> Option<T> {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner.try_recv().ok()
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner.lock().pop_front()
        }
    }

    pub(crate) fn len(&self) -> usize {
        #[cfg(feature = "concurrent-registry")]
        {
            self.inner.len()
        }
        #[cfg(not(feature = "concurrent-registry"))]
        {
            self.inner.lock().len()
        }
    }
}

/// An unbounded queue, as `(producer, consumer)`.
pub(crate) fn queue<T>() -> (QueueSender<T>, QueueReceiver<T>) {
    #[cfg(feature = "concurrent-registry")]
    {
        let (sender, receiver) = flume::unbounded();
        (
            QueueSender { inner: sender },
            QueueReceiver { inner: receiver },
        )
    }
    #[cfg(not(feature = "concurrent-registry"))]
    {
        let shared = alloc::sync::Arc::new(acacia_core::__private::sync::Mutex::new(
            alloc::collections::VecDeque::new(),
        ));
        (
            QueueSender {
                inner: shared.clone(),
            },
            QueueReceiver { inner: shared },
        )
    }
}

#[cfg(test)]
#[path = "tests/registry/mod.rs"]
mod tests;
