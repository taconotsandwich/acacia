use crate::memory::MemoryReservation;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};

struct Entry<T> {
    id: u64,
    value: T,
    next: Option<Box<Entry<T>>>,
    _storage: MemoryReservation,
}

pub(super) struct Registry<T> {
    first: Option<Box<Entry<T>>>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self { first: None }
    }
}

impl<T> Registry<T> {
    pub(super) fn insert(
        &mut self,
        memory: &AudioMemory,
        id: u64,
        value: T,
    ) -> Result<(), AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Entry<T>>() as u64)?;
        self.first = Some(Box::new(Entry {
            id,
            value,
            next: self.first.take(),
            _storage: storage,
        }));
        Ok(())
    }

    pub(super) fn get_mut(&mut self, id: u64) -> Option<&mut T> {
        let mut entry = self.first.as_deref_mut();
        while let Some(current) = entry {
            if current.id == id {
                return Some(&mut current.value);
            }
            entry = current.next.as_deref_mut();
        }
        None
    }

    pub(super) fn remove(&mut self, id: u64) {
        let mut link = &mut self.first;
        while let Some(entry) = link.as_ref() {
            if entry.id == id {
                let mut removed = link.take().expect("entry exists");
                *link = removed.next.take();
                return;
            }
            link = &mut link.as_mut().expect("entry exists").next;
        }
    }
}

impl<T> Drop for Registry<T> {
    fn drop(&mut self) {
        while let Some(mut entry) = self.first.take() {
            self.first = entry.next.take();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/midi/backend_registry.rs"]
mod tests;
