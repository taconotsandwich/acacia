use std::any::TypeId;
use std::cell::RefCell;
use std::cmp::Ordering as CmpOrdering;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Global registry: TypeId -> ComponentTypeId
//
// Rust does NOT monomorphise statics inside generic functions or generic impl
// blocks -- the static is shared across all type parameters. To get a unique
// dense integer per concrete type T we therefore maintain a global map keyed
// by std::any::TypeId and hand out IDs from an AtomicUsize counter.
// ---------------------------------------------------------------------------

static NEXT_COMPONENT_ID: AtomicUsize = AtomicUsize::new(0);

static TYPE_ID_MAP: OnceLock<Mutex<HashMap<TypeId, ComponentTypeId>>> = OnceLock::new();

thread_local! {
    static THREAD_TYPE_ID_CACHE: RefCell<Vec<(TypeId, ComponentTypeId)>> = const {
        RefCell::new(Vec::new())
    };
}

fn type_id_map() -> &'static Mutex<HashMap<TypeId, ComponentTypeId>> {
    TYPE_ID_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

// ---------------------------------------------------------------------------
// ComponentTypeId
// ---------------------------------------------------------------------------

/// A dense, process-local identifier assigned to each distinct component type.
///
/// IDs are handed out by a global atomic counter, so they are unique within a
/// single process but are NOT stable across restarts or shared between
/// processes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct ComponentTypeId(pub usize);

impl ComponentTypeId {
    /// Return the unique `ComponentTypeId` for the concrete type `T`.
    ///
    /// The first call for a given `T` allocates a new ID from the global
    /// counter and caches it. Subsequent calls return from a thread-local
    /// cache; first use on a new thread falls back to the global registry.
    pub fn of<T: 'static>() -> ComponentTypeId {
        let key = TypeId::of::<T>();
        if let Some(id) = THREAD_TYPE_ID_CACHE.with(|cache| {
            cache
                .borrow()
                .iter()
                .find_map(|(cached_key, id)| (*cached_key == key).then_some(*id))
        }) {
            return id;
        }

        let id = {
            let mut map = type_id_map()
                .lock()
                .expect("component type id map poisoned");
            *map.entry(key).or_insert_with(|| {
                ComponentTypeId(NEXT_COMPONENT_ID.fetch_add(1, Ordering::Relaxed))
            })
        };

        THREAD_TYPE_ID_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if !cache.iter().any(|(cached_key, _)| *cached_key == key) {
                cache.push((key, id));
            }
        });

        id
    }

    /// Allocate a fresh `ComponentTypeId` without associating it with a Rust
    /// type. Used for dynamically-registered components (e.g. script slots)
    /// that exist only as type-erased blobs in archetype storage.
    pub fn next_dynamic() -> ComponentTypeId {
        ComponentTypeId(NEXT_COMPONENT_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// Whether this id was issued by [`Self::next_dynamic`].
    ///
    /// Ids issued by [`Self::of`] belong to a Rust type and are never dynamic;
    /// ids the counter has not issued yet are not dynamic either.
    pub fn is_dynamic(self) -> bool {
        let map = type_id_map()
            .lock()
            .expect("component type id map poisoned");
        self.0 < NEXT_COMPONENT_ID.load(Ordering::Relaxed) && !map.values().any(|id| *id == self)
    }
}

/// A typed handle to a component's process-local type id.
///
/// This lets hot systems hoist the `ComponentTypeId::of::<T>()` lookup once
/// and pass the result back to typed ECS accessors without exposing a raw-id
/// path that bypasses the type/id association to every caller.
pub struct TypedComponentTypeId<T: 'static> {
    raw: ComponentTypeId,
    _marker: PhantomData<fn() -> T>,
}

impl<T: 'static> Copy for TypedComponentTypeId<T> {}

impl<T: 'static> Clone for TypedComponentTypeId<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> TypedComponentTypeId<T> {
    pub fn of() -> Self {
        Self {
            raw: ComponentTypeId::of::<T>(),
            _marker: PhantomData,
        }
    }

    pub fn raw(self) -> ComponentTypeId {
        self.raw
    }
}

impl<T: 'static> PartialEq for TypedComponentTypeId<T> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl<T: 'static> Eq for TypedComponentTypeId<T> {}

impl<T: 'static> Hash for TypedComponentTypeId<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl<T: 'static> fmt::Debug for TypedComponentTypeId<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TypedComponentTypeId")
            .field(&self.raw)
            .finish()
    }
}

impl<T: 'static> PartialOrd for TypedComponentTypeId<T> {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

impl<T: 'static> Ord for TypedComponentTypeId<T> {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        self.raw.cmp(&other.raw)
    }
}
