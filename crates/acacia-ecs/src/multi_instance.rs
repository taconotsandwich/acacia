use std::collections::HashMap;

use acacia_core::{ComponentTypeId, Entity};

use crate::column::{ColumnRegistration, OwnedColumn, TypedColumn};
use crate::owned_value::OwnedErasedValue;

/// Side-table storage for extra instances of multi-instance engine components.
///
/// The first instance of a component is always stored in the archetype table
/// (via normal `add_component`), so existing `Query<&T>` and `get_component`
/// work unchanged. Extra instances (2nd, 3rd, ...) are stored here in
/// separate contiguous columns, avoiding archetype fragmentation.
#[derive(Default)]
pub struct MultiInstanceMap {
    /// (entity, base ComponentTypeId) -> column of extra instances.
    storage: HashMap<(Entity, ComponentTypeId), OwnedColumn>,
    /// Per-entity index: entity -> set of base ComponentTypeIds with extras.
    /// Avoids O(N) key scan on despawn.
    entity_index: HashMap<Entity, Vec<ComponentTypeId>>,
    /// Base component id -> safe constructor and optional clone operation.
    registered: HashMap<ComponentTypeId, ColumnRegistration>,
}

impl MultiInstanceMap {
    pub fn new() -> Self {
        Self {
            storage: HashMap::new(),
            entity_index: HashMap::new(),
            registered: HashMap::new(),
        }
    }

    /// Register a component type for multi-instance use. Must be called before
    /// inserting extras for that type. Safe to call multiple times (idempotent).
    pub(crate) fn register(&mut self, base_id: ComponentTypeId, registration: ColumnRegistration) {
        if let Some(existing) = self.registered.get(&base_id) {
            assert!(
                existing.matches(&registration),
                "multi-instance component changed column kind"
            );
            return;
        }
        self.registered.insert(base_id, registration);
    }

    pub fn push_extra_typed<T: Send + Sync + 'static>(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
        value: T,
    ) -> usize {
        let registration = self
            .registered
            .get(&base_id)
            .expect("multi-instance type not registered");
        assert!(
            registration.matches(&ColumnRegistration::typed::<T>()),
            "multi-instance component registration does not match value type"
        );

        let column = self
            .storage
            .entry((entity, base_id))
            .or_insert_with(|| registration.create());
        column.push_typed(value);
        let bases = self.entity_index.entry(entity).or_default();
        if !bases.contains(&base_id) {
            bases.push(base_id);
        }
        column.len() - 1
    }

    /// Push an owned erased extra for `entity`/`base_id`. Returns the extra
    /// index (0-based among extras, i.e. the 2nd overall instance is extra 0).
    pub(crate) fn push_extra_erased(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
        value: OwnedErasedValue,
    ) -> usize {
        let registration = self
            .registered
            .get(&base_id)
            .expect("multi-instance type not registered");
        let column = self
            .storage
            .entry((entity, base_id))
            .or_insert_with(|| registration.create());
        value.transfer(|data| {
            // SAFETY: `value` was constructed for this `base_id`'s registered
            // layout and glue, `transfer` released its drop responsibility
            // before this closure, and its staging allocation is distinct from
            // the column's storage.
            unsafe { column.push(data.as_ptr()) };
        });
        let bases = self.entity_index.entry(entity).or_default();
        if !bases.contains(&base_id) {
            bases.push(base_id);
        }
        column.len() - 1
    }

    /// Return the number of extra instances for `entity`/`base_id`.
    pub fn extra_count(&self, entity: Entity, base_id: ComponentTypeId) -> usize {
        self.storage
            .get(&(entity, base_id))
            .map(|column| column.len())
            .unwrap_or(0)
    }

    /// Return a pointer to extra instance at `extra_index`. Returns `None` if
    /// the index is out of range or no extras exist.
    pub fn get_extra(
        &self,
        entity: Entity,
        base_id: ComponentTypeId,
        extra_index: usize,
    ) -> Option<*const u8> {
        let column = self.storage.get(&(entity, base_id))?;
        if extra_index >= column.len() {
            return None;
        }
        Some(column.ptr_at(extra_index))
    }

    pub(crate) fn get_typed_extras<T: 'static>(
        &self,
        entity: Entity,
        base_id: ComponentTypeId,
    ) -> Option<&[T]> {
        let column = self.storage.get(&(entity, base_id))?;
        Some(
            column
                .get()
                .as_any()
                .downcast_ref::<TypedColumn<T>>()
                .expect("typed multi-instance access resolved to a raw component column")
                .as_slice(),
        )
    }

    /// Remove extra instance at `extra_index` (swap-remove). Returns true if
    /// removed. The component column handles dropping the value.
    pub fn remove_extra(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
        extra_index: usize,
    ) -> bool {
        let (drop_result, became_empty) = {
            let column = match self.storage.get_mut(&(entity, base_id)) {
                Some(column) => column,
                None => return false,
            };
            if extra_index >= column.len() {
                return false;
            }
            let drop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                column.swap_remove(extra_index);
            }));
            (drop_result, column.is_empty())
        };
        if became_empty {
            self.storage.remove(&(entity, base_id));
            if let Some(bases) = self.entity_index.get_mut(&entity) {
                bases.retain(|id| *id != base_id);
                if bases.is_empty() {
                    self.entity_index.remove(&entity);
                }
            }
        }
        if let Err(payload) = drop_result {
            std::panic::resume_unwind(payload);
        }
        true
    }

    pub(crate) fn take_extras(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
    ) -> Option<OwnedColumn> {
        let extras = self.storage.remove(&(entity, base_id))?;
        if let Some(bases) = self.entity_index.get_mut(&entity) {
            bases.retain(|id| *id != base_id);
            if bases.is_empty() {
                self.entity_index.remove(&entity);
            }
        }
        Some(extras)
    }

    pub(crate) fn contains_element_ptr(&self, base_id: ComponentTypeId, ptr: *const u8) -> bool {
        self.storage.iter().any(|((_, stored_id), column)| {
            *stored_id == base_id && column.contains_element_ptr(ptr)
        })
    }

    /// Remove all extra instances for an entity (called on despawn). Column
    /// drop handles each stored value.
    pub fn remove_entity(&mut self, entity: Entity) {
        let Some(base_count) = self.entity_index.get(&entity).map(Vec::len) else {
            return;
        };
        let mut detached = Vec::with_capacity(base_count);
        let bases = self
            .entity_index
            .remove(&entity)
            .expect("entity index entry was just observed");
        for base_id in bases {
            if let Some(column) = self.storage.remove(&(entity, base_id)) {
                detached.push(column);
            }
        }

        let mut first_panic = None;
        for column in detached {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(column)));
            if first_panic.is_none() {
                first_panic = result.err();
            }
        }
        if let Some(payload) = first_panic {
            std::panic::resume_unwind(payload);
        }
    }

    /// Return all base types that have extras on `entity`.
    pub fn entity_base_types(&self, entity: Entity) -> &[ComponentTypeId] {
        self.entity_index
            .get(&entity)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn iter_typed_extras_for_type<T: 'static>(
        &self,
        base_id: ComponentTypeId,
    ) -> impl Iterator<Item = (Entity, &[T])> {
        self.storage
            .iter()
            .filter(move |((_, stored_id), _)| *stored_id == base_id)
            .map(|((entity, _), column)| {
                let typed = column
                    .get()
                    .as_any()
                    .downcast_ref::<TypedColumn<T>>()
                    .expect("typed multi-instance iteration resolved to a raw component column");
                (*entity, typed.as_slice())
            })
    }

    /// Deep-clone all extra instance data. Used by `World::snapshot()`.
    ///
    /// # Panics
    ///
    /// Panics if any column was not registered as clonable.
    pub fn clone_deep(&self) -> Self {
        let mut cloned = Self {
            storage: HashMap::new(),
            entity_index: self.entity_index.clone(),
            registered: HashMap::new(),
        };
        cloned.registered.clone_from(&self.registered);
        for (&key, column) in &self.storage {
            let registration = self
                .registered
                .get(&key.1)
                .expect("stored multi-instance column has no registration");
            cloned
                .storage
                .insert(key, registration.clone_column(column));
        }
        cloned
    }
}

#[cfg(test)]
mod tests {
    use std::alloc::Layout;
    use std::ptr;

    use crate::owned_value::CloneFn;

    use super::*;

    fn entity(index: u32, gen: u32) -> Entity {
        Entity::new(index, gen)
    }

    fn drop_fn_for<T: 'static>() -> Option<unsafe fn(*mut u8)> {
        if std::mem::needs_drop::<T>() {
            // SAFETY: the registered raw column invokes this glue only for an
            // initialized `T` stored with `Layout::new::<T>()`.
            Some(|ptr: *mut u8| unsafe { ptr::drop_in_place(ptr as *mut T) })
        } else {
            None
        }
    }

    #[repr(transparent)]
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct TestComp {
        value: u32,
    }

    fn owned_test_comp(value: TestComp, clone_fn: Option<CloneFn>) -> OwnedErasedValue {
        OwnedErasedValue::from_bytes(
            Layout::new::<TestComp>(),
            None,
            clone_fn,
            &value.value.to_ne_bytes(),
        )
    }

    #[test]
    fn push_and_get_extras() {
        let mut map = MultiInstanceMap::new();
        let e = entity(0, 1);
        let base = ComponentTypeId::next_dynamic();

        map.register(
            base,
            ColumnRegistration::raw(
                base,
                Layout::new::<TestComp>(),
                drop_fn_for::<TestComp>(),
                None,
            ),
        );

        let a = TestComp { value: 10 };
        let b = TestComp { value: 20 };
        assert_eq!(map.push_extra_erased(e, base, owned_test_comp(a, None)), 0);
        assert_eq!(map.push_extra_erased(e, base, owned_test_comp(b, None)), 1);

        assert_eq!(map.extra_count(e, base), 2);

        let ptr0 = map.get_extra(e, base, 0).unwrap();
        let ptr1 = map.get_extra(e, base, 1).unwrap();
        // SAFETY: the checked indices point to initialized `TestComp` rows in
        // the column registered above with `Layout::new::<TestComp>()`.
        unsafe {
            assert_eq!(*(ptr0 as *const TestComp), TestComp { value: 10 });
            assert_eq!(*(ptr1 as *const TestComp), TestComp { value: 20 });
        }
    }

    #[test]
    fn remove_extra_swap_removes() {
        let mut map = MultiInstanceMap::new();
        let e = entity(1, 1);
        let base = ComponentTypeId::next_dynamic();

        map.register(
            base,
            ColumnRegistration::raw(
                base,
                Layout::new::<TestComp>(),
                drop_fn_for::<TestComp>(),
                None,
            ),
        );

        let vals = [
            TestComp { value: 1 },
            TestComp { value: 2 },
            TestComp { value: 3 },
        ];
        for v in &vals {
            map.push_extra_erased(e, base, owned_test_comp(*v, None));
        }

        // Remove index 0 (value 1) — value 3 moves to index 0.
        assert!(map.remove_extra(e, base, 0));
        assert_eq!(map.extra_count(e, base), 2);

        let ptr0 = map.get_extra(e, base, 0).unwrap();
        let ptr1 = map.get_extra(e, base, 1).unwrap();
        // SAFETY: the checked indices point to initialized `TestComp` rows in
        // the column registered above with `Layout::new::<TestComp>()`.
        unsafe {
            assert_eq!(*(ptr0 as *const TestComp), TestComp { value: 3 });
            assert_eq!(*(ptr1 as *const TestComp), TestComp { value: 2 });
        }
    }

    #[test]
    fn remove_extra_cleans_empty() {
        let mut map = MultiInstanceMap::new();
        let e = entity(2, 1);
        let base = ComponentTypeId::next_dynamic();

        map.register(
            base,
            ColumnRegistration::raw(
                base,
                Layout::new::<TestComp>(),
                drop_fn_for::<TestComp>(),
                None,
            ),
        );

        let v = TestComp { value: 42 };
        map.push_extra_erased(e, base, owned_test_comp(v, None));

        assert!(map.remove_extra(e, base, 0));
        assert_eq!(map.extra_count(e, base), 0);
        assert!(map.entity_base_types(e).is_empty());
    }

    #[test]
    fn remove_entity_cleans_all() {
        let mut map = MultiInstanceMap::new();
        let e = entity(3, 1);
        let base_a = ComponentTypeId::next_dynamic();
        let base_b = ComponentTypeId::next_dynamic();

        map.register(
            base_a,
            ColumnRegistration::raw(
                base_a,
                Layout::new::<TestComp>(),
                drop_fn_for::<TestComp>(),
                None,
            ),
        );
        map.register(
            base_b,
            ColumnRegistration::raw(
                base_b,
                Layout::new::<TestComp>(),
                drop_fn_for::<TestComp>(),
                None,
            ),
        );

        let v = TestComp { value: 1 };
        map.push_extra_erased(e, base_a, owned_test_comp(v, None));
        map.push_extra_erased(e, base_b, owned_test_comp(v, None));

        map.remove_entity(e);

        assert_eq!(map.extra_count(e, base_a), 0);
        assert_eq!(map.extra_count(e, base_b), 0);
        assert!(map.entity_base_types(e).is_empty());
    }

    #[test]
    fn remove_out_of_range() {
        let mut map = MultiInstanceMap::new();
        let e = entity(4, 1);
        let base = ComponentTypeId::next_dynamic();

        map.register(
            base,
            ColumnRegistration::raw(
                base,
                Layout::new::<TestComp>(),
                drop_fn_for::<TestComp>(),
                None,
            ),
        );

        let v = TestComp { value: 1 };
        map.push_extra_erased(e, base, owned_test_comp(v, None));

        assert!(!map.remove_extra(e, base, 5));
    }

    #[test]
    fn no_extras_returns_zero() {
        let map = MultiInstanceMap::new();
        let e = entity(5, 1);
        let base = ComponentTypeId::next_dynamic();

        assert_eq!(map.extra_count(e, base), 0);
        assert!(map.get_extra(e, base, 0).is_none());
    }

    #[test]
    fn clone_deep_clones_raw_extras() {
        unsafe fn clone_test_comp(source: *const u8, destination: *mut u8) {
            // SAFETY: raw-column clone glue receives distinct, aligned source
            // and destination storage containing space for one `TestComp`.
            unsafe {
                destination
                    .cast::<TestComp>()
                    .write(*source.cast::<TestComp>());
            }
        }

        let mut map = MultiInstanceMap::new();
        let e = entity(6, 1);
        let base = ComponentTypeId::next_dynamic();
        map.register(
            base,
            ColumnRegistration::raw(base, Layout::new::<TestComp>(), None, Some(clone_test_comp)),
        );

        let value = TestComp { value: 42 };
        map.push_extra_erased(e, base, owned_test_comp(value, Some(clone_test_comp)));

        let cloned = map.clone_deep();
        assert_eq!(cloned.extra_count(e, base), 1);
        // SAFETY: the checked cloned row is an initialized `TestComp` produced
        // by `clone_test_comp` in the correspondingly registered raw column.
        let cloned_value = unsafe {
            *cloned
                .get_extra(e, base, 0)
                .expect("cloned extra must exist")
                .cast::<TestComp>()
        };
        assert_eq!(cloned_value, value);
    }

    #[test]
    fn drop_called_on_remove_entity() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        struct DropTracker {
            counter: Arc<AtomicU32>,
        }
        impl Drop for DropTracker {
            fn drop(&mut self) {
                self.counter.fetch_add(1, Ordering::Relaxed);
            }
        }

        let counter = Arc::new(AtomicU32::new(0));
        let mut map = MultiInstanceMap::new();
        let e = entity(7, 1);
        let base = ComponentTypeId::next_dynamic();

        // SAFETY: the registered raw column invokes this glue only for an
        // initialized `DropTracker` stored with its registered layout.
        let drop_fn: unsafe fn(*mut u8) =
            |ptr| unsafe { ptr::drop_in_place(ptr as *mut DropTracker) };
        map.register(
            base,
            ColumnRegistration::raw(base, Layout::new::<DropTracker>(), Some(drop_fn), None),
        );

        for _ in 0..3 {
            let val = std::mem::ManuallyDrop::new(DropTracker {
                counter: counter.clone(),
            });
            // SAFETY: `val` contains one initialized `DropTracker`, and the
            // slice spans exactly that representation. `ManuallyDrop` has
            // already relinquished the source's drop responsibility.
            unsafe {
                let value = OwnedErasedValue::from_bytes(
                    Layout::new::<DropTracker>(),
                    Some(drop_fn),
                    None,
                    std::slice::from_raw_parts(
                        (&*val as *const DropTracker).cast(),
                        std::mem::size_of::<DropTracker>(),
                    ),
                );
                map.push_extra_erased(e, base, value);
            }
        }

        assert_eq!(counter.load(Ordering::Relaxed), 0);
        map.remove_entity(e);
        assert_eq!(counter.load(Ordering::Relaxed), 3);
    }
}
