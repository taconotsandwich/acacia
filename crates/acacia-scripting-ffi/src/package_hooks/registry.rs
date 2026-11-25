use std::any::TypeId;
use std::sync::RwLock;

pub(crate) struct Registry<T> {
    callbacks: RwLock<Vec<(TypeId, T)>>,
}

impl<T: Copy> Registry<T> {
    pub(crate) const fn new() -> Self {
        Self {
            callbacks: RwLock::new(Vec::new()),
        }
    }

    pub(crate) fn register<Owner: 'static>(&self, callback: T) {
        let mut callbacks = self
            .callbacks
            .write()
            .expect("package hook registry poisoned");
        let owner = TypeId::of::<Owner>();
        if !callbacks.iter().any(|(registered, _)| *registered == owner) {
            callbacks.push((owner, callback));
        }
    }

    pub(crate) fn callbacks(&self) -> Vec<T> {
        self.callbacks
            .read()
            .expect("package hook registry poisoned")
            .iter()
            .map(|(_, callback)| *callback)
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/package_hooks/registry.rs"]
mod tests;
