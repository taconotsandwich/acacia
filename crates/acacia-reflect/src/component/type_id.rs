#[cfg(feature = "std")]
use alloc::vec::Vec;
use core::any::TypeId;
#[cfg(feature = "std")]
use core::cell::{Cell, RefCell};
use core::cmp::Ordering as CmpOrdering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicUsize, Ordering};
#[cfg(feature = "std")]
use std::sync::{Mutex, OnceLock};

use crate::collections::HashMap;

// ---------------------------------------------------------------------------
// Global registry: TypeId -> ComponentTypeId
//
// Rust does NOT monomorphise statics inside generic functions or generic impl
// blocks -- the static is shared across all type parameters. To get a unique
// integer per concrete type T we therefore maintain a global map keyed by
// core::any::TypeId. Typed and dynamic IDs occupy disjoint numeric namespaces:
// a plugin dylib owns another copy of these statics, so sharing one untagged
// sequence lets a plugin-local typed ID select a host dynamic blob column.
// ---------------------------------------------------------------------------

static NEXT_TYPED_COMPONENT_ID: AtomicUsize = AtomicUsize::new(0);
static NEXT_DYNAMIC_COMPONENT_ID: AtomicUsize = AtomicUsize::new(1);

#[cfg(feature = "std")]
static TYPE_ID_MAP: OnceLock<Mutex<HashMap<TypeId, ComponentTypeId>>> = OnceLock::new();

#[cfg(not(feature = "std"))]
static TYPE_ID_MAP: spin::Once<spin::Mutex<HashMap<TypeId, ComponentTypeId>>> = spin::Once::new();

#[cfg(feature = "std")]
std::thread_local! {
    static THREAD_TYPE_ID_CACHE: RefCell<Vec<(TypeId, ComponentTypeId)>> = const {
        RefCell::new(Vec::new())
    };
    /// The type asked for last. Hot loops ask for the same one over and over, and
    /// this answers them with no scan and no destructor registered for the thread.
    static LAST_TYPE_ID: Cell<Option<(TypeId, ComponentTypeId)>> = const { Cell::new(None) };
}

#[cfg(feature = "std")]
fn type_id_map() -> &'static Mutex<HashMap<TypeId, ComponentTypeId>> {
    TYPE_ID_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(not(feature = "std"))]
fn type_id_map() -> &'static spin::Mutex<HashMap<TypeId, ComponentTypeId>> {
    TYPE_ID_MAP.call_once(|| spin::Mutex::new(HashMap::new()))
}

#[cfg(feature = "std")]
#[inline(always)]
fn component_type_id<T: 'static>() -> ComponentTypeId {
    let key = TypeId::of::<T>();
    match LAST_TYPE_ID.get() {
        Some((last, id)) if last == key => id,
        _ => remember_type_id(key),
    }
}

#[cfg(feature = "std")]
#[cold]
fn remember_type_id(key: TypeId) -> ComponentTypeId {
    let id = cached_type_id(key);
    LAST_TYPE_ID.set(Some((key, id)));
    id
}

#[cfg(feature = "std")]
fn cached_type_id(key: TypeId) -> ComponentTypeId {
    if let Some(id) = THREAD_TYPE_ID_CACHE.with(|cache| {
        cache
            .borrow()
            .iter()
            .find_map(|(cached_key, id)| (*cached_key == key).then_some(*id))
    }) {
        return id;
    }

    let id = {
        let mut map = type_id_map().lock().expect("component type id map poisoned");
        *map.entry(key)
            .or_insert_with(|| ComponentTypeId(NEXT_TYPED_COMPONENT_ID.fetch_add(2, Ordering::Relaxed)))
    };

    THREAD_TYPE_ID_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.iter().any(|(cached_key, _)| *cached_key == key) {
            cache.push((key, id));
        }
    });

    id
}

#[cfg(not(feature = "std"))]
fn component_type_id<T: 'static>() -> ComponentTypeId {
    let key = TypeId::of::<T>();
    let mut map = type_id_map().lock();
    *map.entry(key)
        .or_insert_with(|| ComponentTypeId(NEXT_TYPED_COMPONENT_ID.fetch_add(2, Ordering::Relaxed)))
}

fn component_type_id_is_dynamic(id: ComponentTypeId) -> bool {
    id.0 % 2 == 1 && id.0 < NEXT_DYNAMIC_COMPONENT_ID.load(Ordering::Relaxed)
}

fn component_type_id_is_issued(raw: usize) -> bool {
    if raw.is_multiple_of(2) {
        raw < NEXT_TYPED_COMPONENT_ID.load(Ordering::Relaxed)
    } else {
        raw < NEXT_DYNAMIC_COMPONENT_ID.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------------------
// ComponentTypeId
// ---------------------------------------------------------------------------

/// A process-local identifier assigned to each distinct component type.
///
/// Typed IDs are even and dynamically registered IDs are odd. Each namespace is
/// handed out by its own atomic counter, so IDs are unique within one image but
/// are NOT stable across restarts or shared between processes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct ComponentTypeId(usize);

impl ComponentTypeId {
    /// Return the unique `ComponentTypeId` for the concrete type `T`.
    ///
    /// The first call for a given `T` allocates a new ID from the global
    /// typed-ID counter and caches it. Subsequent calls return from a thread-local
    /// cache; first use on a new thread falls back to the global registry.
    /// On a `no_std` build there is no per-thread cache.
    pub fn of<T: 'static>() -> ComponentTypeId {
        component_type_id::<T>()
    }

    /// Allocate a fresh `ComponentTypeId` without associating it with a Rust
    /// type. Used for dynamically-registered components (e.g. script slots)
    /// that exist only as type-erased blobs in archetype storage.
    pub fn next_dynamic() -> ComponentTypeId {
        ComponentTypeId(NEXT_DYNAMIC_COMPONENT_ID.fetch_add(2, Ordering::Relaxed))
    }

    /// Reconstruct a `ComponentTypeId` from a raw value if it was issued in
    /// this process by [`Self::of`] or [`Self::next_dynamic`].
    pub fn from_raw(raw: usize) -> Option<Self> {
        component_type_id_is_issued(raw).then_some(Self(raw))
    }

    /// Reconstruct a `ComponentTypeId` from a raw value without checking that
    /// this process issued it.
    ///
    /// Intended for FFI or wire boundaries that forward an untrusted raw id
    /// into a world or registry lookup that rejects unknown ids.
    pub const fn from_raw_unchecked(raw: usize) -> Self {
        Self(raw)
    }

    /// Return the raw numeric identifier.
    pub const fn value(self) -> usize {
        self.0
    }

    /// Whether this id was issued by [`Self::next_dynamic`].
    ///
    /// Ids issued by [`Self::of`] belong to a Rust type and are never dynamic;
    /// ids the counter has not issued yet are not dynamic either.
    pub fn is_dynamic(self) -> bool {
        component_type_id_is_dynamic(self)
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

    pub fn value(self) -> ComponentTypeId {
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
        f.debug_tuple("TypedComponentTypeId").field(&self.raw).finish()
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
