use alloc::{boxed::Box, vec::Vec};
use core::any::{Any, TypeId};
use core::sync::atomic::{AtomicU64, Ordering};

use crate::{
    borrow::{Borrow, BorrowCell, BorrowMut},
    change_detection::{ChangeClock, ChangeCursor},
    id_map::IdMap,
    query::mark_on_write::MutRef,
    system::param::ResMut,
};

pub use acacia_core::Resource;

/// Type-erased clone function for a resource entry.
type CloneFn = fn(&(dyn Any + Send + Sync)) -> Box<dyn Any + Send + Sync>;

/// A single resource slot: the value plus an optional clone function.
pub(crate) struct ResourceEntry {
    value: Box<dyn Any + Send + Sync>,
    clone_fn: Option<CloneFn>,
}

/// One resource of a [`Resources`], and when it was last written.
pub(crate) struct ResourceSlot {
    key: TypeId,
    cell: BorrowCell<ResourceEntry>,
    /// The cursor of the insertion or of the latest write after it. Beside the
    /// cell, so that asking for it takes no borrow of the value.
    changed: AtomicU64,
}

impl ResourceSlot {
    fn new(key: TypeId, name: &'static str, entry: ResourceEntry, inserted: ChangeCursor) -> Self {
        Self {
            key,
            cell: BorrowCell::new_named(entry, name),
            changed: AtomicU64::new(inserted.value()),
        }
    }

    #[cfg(feature = "std")]
    pub(crate) fn value_mut<R: Resource>(&mut self) -> &mut R {
        self.cell
            .get_mut()
            .value
            .downcast_mut::<R>()
            .expect("resource entry has its registered type")
    }
}

/// The change mark of one resource, at the cursor of the moment it is applied.
pub(crate) struct ResourceMark<'w> {
    changed: &'w AtomicU64,
    clock: &'w ChangeClock,
}

impl ResourceMark<'_> {
    /// When the resource was inserted or, later than that, last written.
    pub(crate) fn changed_at(&self) -> ChangeCursor {
        ChangeCursor::from_raw(self.changed.load(Ordering::Acquire))
    }

    pub(crate) fn mark(self) {
        self.changed.store(self.clock.next().value(), Ordering::Release);
    }
}

/// Type-erased storage for singleton resources.
///
/// Each value has an independent checked borrow so the parallel scheduler can
/// project different resources simultaneously without requiring
/// `&mut Resources`.
pub struct Resources {
    /// Orders every change in the world, of components too. It is kept here so
    /// that a borrowed resource can take a cursor when it is first written.
    pub(crate) clock: ChangeClock,
    /// Where each resource sits in `entries`.
    positions: IdMap<TypeId, usize>,
    entries: Vec<ResourceSlot>,
    /// Where `get_mut` last found one. Callers ask for one resource many times in a
    /// row, and this answers them without hashing. Checked, so it may go stale.
    recent: usize,
}

impl Resources {
    pub fn new() -> Self {
        Self::from_cursor(ChangeCursor::START)
    }

    /// No resources, on a clock that goes on from `cursor`.
    pub(crate) fn from_cursor(cursor: ChangeCursor) -> Self {
        Self {
            clock: ChangeClock::from_cursor(cursor),
            positions: IdMap::default(),
            entries: Vec::new(),
            recent: 0,
        }
    }

    /// Returns whether another resource occupied this key.
    fn put(&mut self, slot: ResourceSlot) -> bool {
        if let Some(&position) = self.positions.get(&slot.key) {
            self.entries[position] = slot;
            return true;
        }
        self.positions.insert(slot.key, self.entries.len());
        self.entries.push(slot);
        false
    }

    fn take(&mut self, key: &TypeId) -> Option<ResourceSlot> {
        let position = self.positions.remove(key)?;
        let slot = self.entries.swap_remove(position);
        if let Some(moved) = self.entries.get(position) {
            self.positions.insert(moved.key, position);
        }
        Some(slot)
    }

    fn slot(&self, key: &TypeId) -> Option<&ResourceSlot> {
        let &position = self.positions.get(key)?;
        Some(&self.entries[position])
    }

    fn insert_entry<R: Resource>(&mut self, entry: ResourceEntry) {
        let inserted = self.clock.next_exclusive();
        self.put(ResourceSlot::new(
            TypeId::of::<R>(),
            core::any::type_name::<R>(),
            entry,
            inserted,
        ));
    }

    /// Insert a resource without a clone function. The resource will be
    /// skipped during `World::snapshot()`.
    pub fn insert<R: Resource>(&mut self, resource: R) {
        self.insert_entry::<R>(ResourceEntry {
            value: Box::new(resource),
            clone_fn: None,
        });
    }

    /// Insert a resource with a type-erased clone function so that
    /// `World::snapshot()` can deep-clone it.
    pub fn insert_cloneable<R: Resource + Clone>(&mut self, resource: R) {
        self.insert_entry::<R>(ResourceEntry {
            value: Box::new(resource),
            clone_fn: Some(|any: &(dyn Any + Send + Sync)| -> Box<dyn Any + Send + Sync> {
                Box::new(any.downcast_ref::<R>().unwrap().clone())
            }),
        });
    }

    /// The resource, marked changed on its first write.
    pub fn get_mut<R: Resource>(&mut self) -> Option<MutRef<'_, R>> {
        let key = TypeId::of::<R>();
        let position = match self.entries.get(self.recent) {
            Some(recent) if recent.key == key => self.recent,
            _ => {
                let &position = self.positions.get(&key)?;
                self.recent = position;
                position
            }
        };
        let slot = &mut self.entries[position];
        let value = slot.cell.get_mut().value.downcast_mut::<R>()?;
        let mark = ResourceMark {
            changed: &slot.changed,
            clock: &self.clock,
        };
        Some(MutRef::resource(value, mark))
    }

    /// Acquire a checked shared resource projection without requiring `&mut self`.
    pub fn borrow<R: Resource>(&self) -> Option<Borrow<'_, R>> {
        self.borrow_with_change::<R>().map(|(value, _)| value)
    }

    /// [`borrow`](Self::borrow), and when the resource was inserted or, later
    /// than that, last written.
    pub(crate) fn borrow_with_change<R: Resource>(&self) -> Option<(Borrow<'_, R>, ChangeCursor)> {
        let slot = self.slot(&TypeId::of::<R>())?;
        let value = Borrow::map(slot.cell.borrow(), |entry| {
            entry
                .value
                .downcast_ref::<R>()
                .expect("resource type id resolved to a different type")
        });
        // Under the borrow, so no writer comes between the value and its mark.
        let changed = ChangeCursor::from_raw(slot.changed.load(Ordering::Acquire));
        Some((value, changed))
    }

    /// Acquire a checked exclusive resource projection without requiring `&mut self`.
    /// The resource is marked changed on its first write.
    pub fn borrow_mut<R: Resource>(&self) -> Option<ResMut<'_, R>> {
        let slot = self.slot(&TypeId::of::<R>())?;
        let value = BorrowMut::try_map(slot.cell.borrow_mut(), |entry| entry.value.downcast_mut::<R>()).ok()?;
        let mark = ResourceMark {
            changed: &slot.changed,
            clock: &self.clock,
        };
        Some(ResMut::new(value, mark))
    }

    pub fn remove<R: Resource>(&mut self) -> Option<R> {
        self.take(&TypeId::of::<R>())
            .and_then(|slot| slot.cell.into_inner().value.downcast::<R>().ok())
            .map(|boxed| *boxed)
    }

    #[cfg(feature = "std")]
    pub(crate) fn take_slot<R: Resource>(&mut self) -> Option<ResourceSlot> {
        self.take(&TypeId::of::<R>())
    }

    /// Put a scoped resource back, marked changed when the scope has
    /// `written` it. Return whether another resource occupied its key.
    #[cfg(feature = "std")]
    pub(crate) fn restore_slot(&mut self, mut slot: ResourceSlot, written: bool) -> bool {
        if written {
            *slot.changed.get_mut() = self.clock.next_exclusive().value();
        }
        self.put(slot)
    }

    pub fn contains<R: Resource>(&self) -> bool {
        self.positions.contains_key(&TypeId::of::<R>())
    }

    /// Produce a new `Resources` containing deep clones of every entry that
    /// has a clone function. Entries without a clone function are silently
    /// skipped -- this is intentional for non-cloneable resources such as GPU
    /// handles and script hosts.
    pub fn clone_cloneable(&self) -> Self {
        let mut cloned = Self::from_cursor(self.clock.current());
        for slot in &self.entries {
            let entry = slot.cell.borrow();
            if let Some(clone_fn) = entry.clone_fn {
                let entry = ResourceEntry {
                    value: clone_fn(&*entry.value),
                    clone_fn: entry.clone_fn,
                };
                let changed = ChangeCursor::from_raw(slot.changed.load(Ordering::Acquire));
                cloned.put(ResourceSlot::new(slot.key, slot.cell.name(), entry, changed));
            }
        }
        cloned
    }
}

impl Default for Resources {
    fn default() -> Self {
        Self::new()
    }
}

/// Guards field-based auto-trait inference that a hand-written `Send`/`Sync` impl would suppress.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Resources>();
};

#[cfg(test)]
#[path = "tests/resource/mod.rs"]
mod tests;
