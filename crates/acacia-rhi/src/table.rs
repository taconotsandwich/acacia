use crate::{Handle, ObjectKind, RhiError, RhiResult};

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// Storage for one kind of backend-owned object, keyed by [`Handle`].
///
/// The index, generation and occupancy check that decides whether a handle is
/// live lives here rather than in each backend, so a stale handle is rejected
/// identically whichever backend produced it. `generation_tag` occupies the top
/// byte of every generation this table issues, which keeps handles of one kind
/// from resolving in the table of another.
pub struct Table<T> {
    kind: ObjectKind,
    generation_tag: u8,
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

impl<T> Table<T> {
    #[must_use]
    pub const fn new(kind: ObjectKind, generation_tag: u8) -> Self {
        Self {
            kind,
            generation_tag,
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    pub fn insert<M>(&mut self, value: T) -> Handle<M> {
        let index = if let Some(index) = self.free.pop() {
            self.slots[index as usize].value = Some(value);
            index
        } else {
            let index = u32::try_from(self.slots.len()).expect("RHI object table exhausted");
            self.slots.push(Slot {
                generation: self.initial_generation(),
                value: Some(value),
            });
            index
        };
        Handle::from_parts(index, self.slots[index as usize].generation)
            .expect("table generations are nonzero")
    }

    pub fn get<M>(&self, handle: Handle<M>) -> RhiResult<&T> {
        let Some(slot) = self.slots.get(handle.index() as usize) else {
            return Err(self.invalid(handle));
        };
        if slot.generation != handle.generation() {
            return Err(self.invalid(handle));
        }
        slot.value.as_ref().ok_or_else(|| self.invalid(handle))
    }

    pub fn get_cloned<M>(&self, handle: Handle<M>) -> RhiResult<T>
    where
        T: Clone,
    {
        self.get(handle).cloned()
    }

    pub fn get_mut<M>(&mut self, handle: Handle<M>) -> RhiResult<&mut T> {
        let invalid = RhiError::InvalidHandle {
            kind: self.kind,
            bits: handle.to_bits(),
        };
        let Some(slot) = self.slots.get_mut(handle.index() as usize) else {
            return Err(invalid);
        };
        if slot.generation != handle.generation() {
            return Err(invalid);
        }
        slot.value.as_mut().ok_or(invalid)
    }

    pub fn remove<M>(&mut self, handle: Handle<M>) -> RhiResult<T> {
        let invalid = RhiError::InvalidHandle {
            kind: self.kind,
            bits: handle.to_bits(),
        };
        let Some(slot) = self.slots.get_mut(handle.index() as usize) else {
            return Err(invalid);
        };
        if slot.generation != handle.generation() {
            return Err(invalid);
        }
        let Some(value) = slot.value.take() else {
            return Err(invalid);
        };
        slot.generation = next_generation(self.generation_tag, slot.generation);
        self.free.push(handle.index());
        Ok(value)
    }

    pub fn remove_where(&mut self, mut predicate: impl FnMut(&T) -> bool) -> Vec<T> {
        let mut removed = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.value.as_ref().is_some_and(&mut predicate) {
                let value = slot.value.take().expect("predicate observed a live value");
                slot.generation = next_generation(self.generation_tag, slot.generation);
                self.free.push(index as u32);
                removed.push(value);
            }
        }
        removed
    }

    pub fn any(&self, predicate: impl FnMut(&T) -> bool) -> bool {
        self.slots
            .iter()
            .filter_map(|slot| slot.value.as_ref())
            .any(predicate)
    }

    #[cfg(test)]
    fn contains<M>(&self, handle: Handle<M>) -> bool {
        self.get(handle).is_ok()
    }

    const fn initial_generation(&self) -> u32 {
        (self.generation_tag as u32) << 24 | 1
    }

    fn invalid<M>(&self, handle: Handle<M>) -> RhiError {
        RhiError::InvalidHandle {
            kind: self.kind,
            bits: handle.to_bits(),
        }
    }
}

fn next_generation(tag: u8, current: u32) -> u32 {
    let counter = (current & 0x00ff_ffff).wrapping_add(1) & 0x00ff_ffff;
    (u32::from(tag) << 24) | counter.max(1)
}

#[cfg(test)]
mod tests {
    use crate::{BufferHandle, ObjectKind, TextureHandle};

    use super::Table;

    #[test]
    fn stale_generation_is_rejected_after_slot_reuse() {
        let mut table = Table::new(ObjectKind::Buffer, 1);
        let first: BufferHandle = table.insert(11);
        assert_eq!(table.remove(first).expect("first handle is live"), 11);
        let second: BufferHandle = table.insert(22);
        assert_eq!(first.index(), second.index());
        assert_ne!(first.generation(), second.generation());
        assert!(table.get(first).is_err());
        assert_eq!(table.get(second).copied().expect("second is live"), 22);
    }

    #[test]
    fn per_kind_generation_tags_reject_retyped_bits() {
        let mut buffers = Table::new(ObjectKind::Buffer, 1);
        let mut textures = Table::new(ObjectKind::Texture, 2);
        let buffer: BufferHandle = buffers.insert(3);
        let _texture: TextureHandle = textures.insert(4);
        let forged = TextureHandle::from_bits(buffer.to_bits()).expect("bits have a generation");
        assert!(textures.get(forged).is_err());
        assert!(buffers.contains(BufferHandle::from_bits(buffer.to_bits()).unwrap()));
    }
}
