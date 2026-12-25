use core::any::TypeId;
use std::sync::RwLock;

/// Callbacks that packages register once each, kept in the order they came.
pub struct Registry<T> {
    callbacks: RwLock<Vec<(TypeId, T)>>,
}

impl<T: Copy> Default for Registry<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> Registry<T> {
    pub const fn new() -> Self {
        Self {
            callbacks: RwLock::new(Vec::new()),
        }
    }

    /// Adds `callback` for `Owner`; a second one of the same owner does nothing.
    pub fn register<Owner: 'static>(&self, callback: T) {
        let mut callbacks = self.callbacks.write().expect("package hook registry poisoned");
        let owner = TypeId::of::<Owner>();
        if !callbacks.iter().any(|(registered, _)| *registered == owner) {
            callbacks.push((owner, callback));
        }
    }

    /// The callbacks, copied out so that none runs under the lock.
    pub fn callbacks(&self) -> Vec<T> {
        self.callbacks
            .read()
            .expect("package hook registry poisoned")
            .iter()
            .map(|(_, callback)| *callback)
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/hook_registry/mod.rs"]
mod tests;
