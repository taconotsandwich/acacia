use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

pub(super) struct Entry<T> {
#[cfg(feature="test-support")]
    pub id: u64,
#[cfg(not(feature="test-support"))]
    id: u64,
#[cfg(feature="test-support")]
    pub value: T,
#[cfg(not(feature="test-support"))]
    value: T,
    next: Option<Box<Entry<T>>>,
    _storage: MemoryReservation,
}
}

test_access! {

pub(super) struct Registry<T> {
    first: Option<Box<Entry<T>>>,
}
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self { first: None }
    }
}

impl<T> Registry<T> {
    test_access! {
        #[cfg(any(target_os = "android", any(test, feature = "test-support")))]
        pub(super) fn insert(
            &mut self,
            memory: &AudioMemory,
            id: u64,
            value: T,
        ) -> Result<(), AudioError> {
            self.push(Self::prepare(memory, id, value)?);
            Ok(())
        }
    }

    test_access! {

        pub(super) fn prepare(
            memory: &AudioMemory,
            id: u64,
            value: T,
        ) -> Result<Box<Entry<T>>, AudioError> {
            let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Entry<T>>() as u64)?;
            Ok(Box::new(Entry {
                id,
                value,
                next: None,
                _storage: storage,
            }))
        }
    }

    test_access! {

        pub(super) fn push(&mut self, mut entry: Box<Entry<T>>) {
            entry.next = self.first.take();
            self.first = Some(entry);
        }
    }

    test_access! {

        #[cfg(any(target_os = "android", any(test, feature = "test-support")))]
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
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn find(&self, matches: impl Fn(&T) -> bool) -> Option<&T> {
        let mut entry = self.first.as_deref();
        while let Some(current) = entry {
            if matches(&current.value) {
                return Some(&current.value);
            }
            entry = current.next.as_deref();
        }
        None
    }
    test_access! {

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
}

impl<T> Drop for Registry<T> {
    fn drop(&mut self) {
        while let Some(mut entry) = self.first.take() {
            self.first = entry.next.take();
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl<T> Entry<T> {
    pub(super) fn value_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

#[cfg(test)]
#[path = "../../tests/midi/backend_registry.rs"]
pub(crate) mod tests;
