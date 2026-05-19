use crate::error::GpuError;
use crate::handle::Handle;

struct SlotEntry<T> {
    generation: u32,
    value: Option<T>,
}

/// Generational slot map for GPU resource storage. Not public -- used internally
/// by resource stores.
///
/// `T` is the stored value type (e.g. `wgpu::Buffer`). Handles returned are
/// `Handle<T>` with the same `T`.
///
/// Generation starts at 1; generation 0 is reserved for invalid/placeholder handles.
pub(crate) struct SlotMap<T> {
    entries: Vec<SlotEntry<T>>,
    free_list: Vec<u32>,
    kind: &'static str,
}

impl<T> SlotMap<T> {
    pub fn new(kind: &'static str) -> Self {
        Self {
            entries: Vec::new(),
            free_list: Vec::new(),
            kind,
        }
    }

    pub fn insert(&mut self, value: T) -> Handle<T> {
        if let Some(index) = self.free_list.pop() {
            let entry = &mut self.entries[index as usize];
            entry.value = Some(value);
            Handle::new(index, entry.generation)
        } else {
            let index = self.entries.len() as u32;
            self.entries.push(SlotEntry {
                generation: 1,
                value: Some(value),
            });
            Handle::new(index, 1)
        }
    }

    pub fn get(&self, handle: Handle<T>) -> Result<&T, GpuError> {
        let index = handle.index() as usize;
        let entry = self.entries.get(index).ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: 0,
        })?;
        if entry.generation != handle.generation() {
            return Err(GpuError::InvalidHandle {
                kind: self.kind,
                index: handle.index(),
                expected: handle.generation(),
                actual: entry.generation,
            });
        }
        entry.value.as_ref().ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: entry.generation,
        })
    }

    #[allow(dead_code)]
    pub fn get_mut(&mut self, handle: Handle<T>) -> Result<&mut T, GpuError> {
        let index = handle.index() as usize;
        let entry = self.entries.get_mut(index).ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: 0,
        })?;
        if entry.generation != handle.generation() {
            return Err(GpuError::InvalidHandle {
                kind: self.kind,
                index: handle.index(),
                expected: handle.generation(),
                actual: entry.generation,
            });
        }
        entry.value.as_mut().ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: entry.generation,
        })
    }

    pub fn remove(&mut self, handle: Handle<T>) -> Result<T, GpuError> {
        let index = handle.index() as usize;
        let entry = self.entries.get_mut(index).ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: 0,
        })?;
        if entry.generation != handle.generation() {
            return Err(GpuError::InvalidHandle {
                kind: self.kind,
                index: handle.index(),
                expected: handle.generation(),
                actual: entry.generation,
            });
        }
        let value = entry.value.take().ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: entry.generation,
        })?;
        entry.generation = entry.generation.wrapping_add(1);
        self.free_list.push(handle.index());
        Ok(value)
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.iter().filter(|e| e.value.is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // In tests, T can be a simple type like u32 or String.

    #[test]
    fn insert_and_get() {
        let mut map = SlotMap::<String>::new("test");
        let h = map.insert("hello".to_string());
        assert_eq!(map.get(h).unwrap(), "hello");
    }

    #[test]
    fn insert_and_get_mut() {
        let mut map = SlotMap::<String>::new("test");
        let h = map.insert("hello".to_string());
        *map.get_mut(h).unwrap() = "world".to_string();
        assert_eq!(map.get(h).unwrap(), "world");
    }

    #[test]
    fn len_tracks_live_entries() {
        let mut map = SlotMap::<u32>::new("test");
        assert_eq!(map.len(), 0);
        let a = map.insert(1);
        let _b = map.insert(2);
        assert_eq!(map.len(), 2);
        map.remove(a).unwrap();
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn remove_returns_value() {
        let mut map = SlotMap::<String>::new("test");
        let h = map.insert("data".to_string());
        let val = map.remove(h).unwrap();
        assert_eq!(val, "data");
    }

    #[test]
    fn stale_handle_returns_error() {
        let mut map = SlotMap::<u32>::new("buffer");
        let h = map.insert(42);
        map.remove(h).unwrap();
        let err = map.get(h).unwrap_err();
        match err {
            GpuError::InvalidHandle { kind, .. } => assert_eq!(kind, "buffer"),
            _ => panic!("expected InvalidHandle"),
        }
    }

    #[test]
    fn generation_increments_on_remove() {
        let mut map = SlotMap::<u32>::new("test");
        let h1 = map.insert(1);
        assert_eq!(h1.generation(), 1);
        map.remove(h1).unwrap();
        let h2 = map.insert(2);
        assert_eq!(h2.generation(), 2);
        assert_eq!(h2.index(), h1.index());
    }

    #[test]
    fn index_reuse_via_free_list() {
        let mut map = SlotMap::<u32>::new("test");
        let h1 = map.insert(10);
        let _h2 = map.insert(20);
        let idx1 = h1.index();
        map.remove(h1).unwrap();
        let h3 = map.insert(30);
        assert_eq!(h3.index(), idx1);
        assert_eq!(map.get(h3).unwrap(), &30);
    }

    #[test]
    fn out_of_bounds_index() {
        let map = SlotMap::<u32>::new("test");
        let fake: Handle<u32> = Handle::new(999, 1);
        assert!(map.get(fake).is_err());
    }

    #[test]
    fn double_remove_returns_error() {
        let mut map = SlotMap::<u32>::new("test");
        let h = map.insert(42);
        map.remove(h).unwrap();
        assert!(map.remove(h).is_err());
    }
}
