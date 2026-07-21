use acacia_rhi::{Handle, ObjectKind, RhiError, RhiResult};

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

pub(crate) struct Table<T> {
    kind: ObjectKind,
    generation_tag: u8,
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

impl<T> Table<T> {
    pub(crate) const fn new(kind: ObjectKind, generation_tag: u8) -> Self {
        Self {
            kind,
            generation_tag,
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    pub(crate) fn insert<M>(&mut self, value: T) -> Handle<M> {
        let index = if let Some(index) = self.free.pop() {
            self.slots[index as usize].value = Some(value);
            index
        } else {
            let index = u32::try_from(self.slots.len()).expect("Metal RHI object table exhausted");
            self.slots.push(Slot {
                generation: self.initial_generation(),
                value: Some(value),
            });
            index
        };
        Handle::from_parts(index, self.slots[index as usize].generation)
            .expect("table generations are nonzero")
    }

    pub(crate) fn get<M>(&self, handle: Handle<M>) -> RhiResult<&T> {
        let Some(slot) = self.slots.get(handle.index() as usize) else {
            return Err(self.invalid(handle));
        };
        if slot.generation != handle.generation() {
            return Err(self.invalid(handle));
        }
        slot.value.as_ref().ok_or_else(|| self.invalid(handle))
    }

    pub(crate) fn get_mut<M>(&mut self, handle: Handle<M>) -> RhiResult<&mut T> {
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

    pub(crate) fn remove<M>(&mut self, handle: Handle<M>) -> RhiResult<T> {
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
        let value = slot.value.take().ok_or(invalid)?;
        slot.generation = next_generation(self.generation_tag, slot.generation);
        self.free.push(handle.index());
        Ok(value)
    }

    pub(crate) fn remove_where(&mut self, mut predicate: impl FnMut(&T) -> bool) -> Vec<T> {
        let mut removed = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.value.as_ref().is_some_and(&mut predicate) {
                removed.push(slot.value.take().expect("live value was just observed"));
                slot.generation = next_generation(self.generation_tag, slot.generation);
                self.free.push(index as u32);
            }
        }
        removed
    }

    pub(crate) fn any(&self, predicate: impl FnMut(&T) -> bool) -> bool {
        self.slots
            .iter()
            .filter_map(|slot| slot.value.as_ref())
            .any(predicate)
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
    use acacia_rhi::{BufferHandle, ObjectKind};

    use super::Table;

    #[test]
    fn stale_handle_is_rejected_after_reuse() {
        let mut table = Table::new(ObjectKind::Buffer, 1);
        let first: BufferHandle = table.insert(4);
        assert_eq!(table.remove(first).unwrap(), 4);
        let second: BufferHandle = table.insert(8);
        assert_eq!(first.index(), second.index());
        assert_ne!(first.generation(), second.generation());
        assert!(table.get(first).is_err());
        assert_eq!(*table.get(second).unwrap(), 8);
    }
}
