use std::alloc::Layout;
use std::any::TypeId;
use std::cell::RefCell;
use std::cmp::Ordering as CmpOrdering;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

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
/// and pass the result back to typed ECS accessors without exposing an unsafe
/// raw-id path to every caller.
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

// ---------------------------------------------------------------------------
// Component glue
// ---------------------------------------------------------------------------

/// Drop glue for one component representation.
///
/// The glue receives the bytes of exactly one live value of the layout it was
/// built for and drops that value in place without freeing the storage.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct DropFn {
    layout: Layout,
    glue: Arc<dyn Fn(&mut [u8]) + Send + Sync>,
}

impl DropFn {
    /// Build drop glue for values of `layout`.
    ///
    /// This is safe to call with any closure: [`DropFn::call`] hands the glue
    /// bytes its caller has already declared dead, so glue that does nothing
    /// leaks the value and glue that writes to the bytes writes to a value
    /// that is never used again.
    pub fn new(layout: Layout, glue: impl Fn(&mut [u8]) + Send + Sync + 'static) -> Self {
        Self {
            layout,
            glue: Arc::new(glue),
        }
    }

    /// The layout of the values this glue drops.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Drop the value stored in `bytes` in place.
    ///
    /// # Safety
    ///
    /// `bytes` must hold exactly one live value of the representation this
    /// glue was built for, and the caller must never use those bytes as that
    /// value again.
    ///
    /// # Panics
    ///
    /// Panics if `bytes.len()` differs from the layout size or `bytes` is not
    /// aligned for the layout.
    pub unsafe fn call(&self, bytes: &mut [u8]) {
        assert_eq!(
            bytes.len(),
            self.layout.size(),
            "drop glue received a byte length that does not match its layout"
        );
        assert!(
            bytes.as_ptr().addr().is_multiple_of(self.layout.align()),
            "drop glue received misaligned bytes"
        );
        (self.glue)(bytes);
    }
}

/// Clone glue for one component representation.
///
/// The glue reads exactly one live value from its source and writes exactly
/// one fully initialized, independently owned clone into its destination.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct CloneFn {
    layout: Layout,
    glue: Arc<dyn Fn(&[u8], &mut [MaybeUninit<u8>]) + Send + Sync>,
}

impl CloneFn {
    /// Build clone glue for values of `layout`.
    ///
    /// # Safety
    ///
    /// Given a source holding one live value of `layout`'s representation and a
    /// destination of the same length, `glue` must write exactly one fully
    /// initialized, independently owned clone of that value into the
    /// destination and must not read the destination before writing it.
    pub unsafe fn new(
        layout: Layout,
        glue: impl Fn(&[u8], &mut [MaybeUninit<u8>]) + Send + Sync + 'static,
    ) -> Self {
        Self {
            layout,
            glue: Arc::new(glue),
        }
    }

    /// The layout of the values this glue clones.
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Clone the value stored in `source` into `destination`.
    ///
    /// # Safety
    ///
    /// `source` must hold exactly one live value of the representation this
    /// glue was built for; `destination` must be storage the caller owns and
    /// may treat as one live value of that representation afterwards; the two
    /// must not overlap.
    ///
    /// # Panics
    ///
    /// Panics if either length differs from the layout size or either slice is
    /// not aligned for the layout.
    pub unsafe fn call(&self, source: &[u8], destination: &mut [MaybeUninit<u8>]) {
        let size = self.layout.size();
        let align = self.layout.align();
        assert_eq!(
            source.len(),
            size,
            "clone glue received a source length that does not match its layout"
        );
        assert_eq!(
            destination.len(),
            size,
            "clone glue received a destination length that does not match its layout"
        );
        assert!(
            source.as_ptr().addr().is_multiple_of(align),
            "clone glue received a misaligned source"
        );
        assert!(
            destination.as_ptr().addr().is_multiple_of(align),
            "clone glue received a misaligned destination"
        );
        (self.glue)(source, destination);
    }
}

// ---------------------------------------------------------------------------
// Requirement & hook types
// ---------------------------------------------------------------------------

/// What happens when a component that is required by another is removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalPolicy {
    /// Block removal if a dependent component is still present (default).
    Prevent,
    /// Also remove the dependent component.
    Cascade,
    /// Log a warning but allow the removal.
    Warn,
}

/// A component that must be present alongside another.
#[allow(clippy::type_complexity)]
#[derive(Clone)]
pub struct RequiredComponent {
    pub type_id: ComponentTypeId,
    pub name: &'static str,
    /// Writes default bytes for this component into the buffer. `None` if no
    /// default is available (caller must supply data).
    pub default_fn: Option<Arc<dyn Fn(&mut Vec<u8>) + Send + Sync>>,
    pub removal_policy: RemovalPolicy,
}

// ---------------------------------------------------------------------------
// ComponentInfo
// ---------------------------------------------------------------------------

/// Metadata about a single component type: memory layout, drop glue, clone
/// glue, and a human-readable name.
#[derive(Clone)]
pub struct ComponentInfo {
    pub type_id: ComponentTypeId,
    pub layout: Layout,
    /// Drop glue carrying its layout. `None` when `T: !Drop`; when present it
    /// is called only through [`DropFn::call`].
    pub drop_fn: Option<DropFn>,
    /// Optional clone glue carrying its layout, called only through
    /// [`CloneFn::call`].
    pub clone_fn: Option<CloneFn>,
    pub name: &'static str,
    /// Whether callers may copy this component's complete byte representation.
    /// This is enabled only for components registered through the dynamic path.
    pub byte_accessible: bool,
    /// Components that must be present on any entity that has this component.
    pub required_components: Vec<RequiredComponent>,
}

impl ComponentInfo {
    /// Build a `ComponentInfo` from the concrete type `T`.
    ///
    /// `clone_fn` is set to `None`; use `of_clone` when `T: Clone`.
    pub fn of<T: Send + Sync + 'static>(name: &'static str) -> Self {
        let drop_fn = std::mem::needs_drop::<T>().then(|| {
            DropFn::new(Layout::new::<T>(), |bytes| {
                // SAFETY: `call` checked the length and alignment against `T`'s
                // layout, and its contract makes `bytes` one live `T` that is
                // never used as a `T` again.
                unsafe { ptr::drop_in_place(bytes.as_mut_ptr().cast::<T>()) }
            })
        });

        ComponentInfo {
            type_id: ComponentTypeId::of::<T>(),
            layout: Layout::new::<T>(),
            drop_fn,
            clone_fn: None,
            name,
            byte_accessible: false,
            required_components: Vec::new(),
        }
    }

    /// Build a `ComponentInfo` for a `Clone + Send + Sync + 'static` type.
    ///
    /// Identical to `of` but also fills in `clone_fn`.
    pub fn of_clone<T: Clone + Send + Sync + 'static>(name: &'static str) -> Self {
        let mut info = Self::of::<T>(name);
        // SAFETY: the glue reads one live `T` from the checked source and writes
        // exactly one clone into the checked destination, so it satisfies
        // `CloneFn::new`'s contract; the closure body runs inside this block.
        info.clone_fn = Some(unsafe {
            CloneFn::new(Layout::new::<T>(), |source, destination| {
                let cloned = (*source.as_ptr().cast::<T>()).clone();
                ptr::write(destination.as_mut_ptr().cast::<T>(), cloned);
            })
        });
        info
    }

    /// Declare that this component requires `R` with a default value.
    #[allow(clippy::type_complexity)]
    pub fn add_required<R: Default + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
        removal_policy: RemovalPolicy,
    ) -> &mut Self {
        let type_id = ComponentTypeId::of::<R>();
        let default_fn: Arc<dyn Fn(&mut Vec<u8>) + Send + Sync> = Arc::new(|buf| {
            let val = R::default();
            let size = std::mem::size_of::<R>();
            buf.reserve(size);
            unsafe {
                let src = &val as *const R as *const u8;
                buf.extend_from_slice(std::slice::from_raw_parts(src, size));
            }
            std::mem::forget(val);
        });
        self.required_components.push(RequiredComponent {
            type_id,
            name,
            default_fn: Some(default_fn),
            removal_policy,
        });
        self
    }

    /// Declare a requirement by dynamic id.
    ///
    /// # Safety
    ///
    /// If `default_fn` is present, every successful call must append exactly
    /// one complete, valid, owned value of the representation registered for
    /// `type_id`. That representation must be `Send + Sync + 'static`.
    #[allow(clippy::type_complexity)]
    pub unsafe fn add_required_by_id(
        &mut self,
        type_id: ComponentTypeId,
        name: &'static str,
        default_fn: Option<Arc<dyn Fn(&mut Vec<u8>) + Send + Sync>>,
        removal_policy: RemovalPolicy,
    ) -> &mut Self {
        self.required_components.push(RequiredComponent {
            type_id,
            name,
            default_fn,
            removal_policy,
        });
        self
    }
}

// ---------------------------------------------------------------------------
// ComponentRegistry
// ---------------------------------------------------------------------------

/// A registry that maps `ComponentTypeId` values to their `ComponentInfo`.
///
/// This is the single source of truth for which component types are known to
/// the engine at runtime. Typically there is one registry per `World`.
#[derive(Clone)]
pub struct ComponentRegistry {
    infos: Vec<ComponentInfo>,
    by_type: HashMap<ComponentTypeId, usize>,
    /// Reverse map: for each component type id, which component types require it.
    required_by: HashMap<ComponentTypeId, Vec<ComponentTypeId>>,
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self {
            infos: Vec::new(),
            by_type: HashMap::new(),
            required_by: HashMap::new(),
        }
    }

    /// Register component type `T` under `name` and return its
    /// `ComponentTypeId`.
    ///
    /// # Panics
    ///
    /// Panics if `T` has already been registered with this registry.
    pub fn register<T: Send + Sync + 'static>(&mut self, name: &'static str) -> ComponentTypeId {
        let info = ComponentInfo::of::<T>(name);
        let id = info.type_id;

        if self.by_type.contains_key(&id) {
            panic!(
                "component type '{}' (id={}) is already registered",
                name, id.0
            );
        }

        let index = self.infos.len();
        self.infos.push(info);
        self.by_type.insert(id, index);
        id
    }

    /// Register a component under an id from [`ComponentTypeId::next_dynamic`]
    /// with an explicit layout and optional glue, without a Rust type.
    ///
    /// The layout and glue are the representation every by-id write into this
    /// component's storage must satisfy; those writes carry the contract.
    ///
    /// # Panics
    ///
    /// Panics if `id` is not a dynamic id, if a supplied glue was built for a
    /// different layout, or if `id` is already registered with this registry.
    pub fn register_by_id(
        &mut self,
        id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
        name: &'static str,
    ) -> ComponentTypeId {
        assert!(
            id.is_dynamic(),
            "component id {} is not a dynamic id: register_by_id accepts only ids from ComponentTypeId::next_dynamic",
            id.0
        );
        if let Some(drop_fn) = &drop_fn {
            assert_eq!(
                drop_fn.layout(),
                layout,
                "component '{name}' drop glue was built for a different layout"
            );
        }
        if let Some(clone_fn) = &clone_fn {
            assert_eq!(
                clone_fn.layout(),
                layout,
                "component '{name}' clone glue was built for a different layout"
            );
        }
        if self.by_type.contains_key(&id) {
            panic!(
                "component type '{}' (id={}) is already registered",
                name, id.0
            );
        }

        let index = self.infos.len();
        self.infos.push(ComponentInfo {
            type_id: id,
            layout,
            drop_fn,
            clone_fn,
            name,
            byte_accessible: true,
            required_components: Vec::new(),
        });
        self.by_type.insert(id, index);
        id
    }

    /// Look up `ComponentInfo` by id.
    pub fn get(&self, id: ComponentTypeId) -> Option<&ComponentInfo> {
        let &index = self.by_type.get(&id)?;
        self.infos.get(index)
    }

    fn get_mut(&mut self, id: ComponentTypeId) -> Option<&mut ComponentInfo> {
        let &index = self.by_type.get(&id)?;
        self.infos.get_mut(index)
    }

    /// Add a typed required component to an existing registration.
    ///
    /// Returns `false` if `component_id` is not registered. Call
    /// [`Self::rebuild_required_by`] after all requirements are installed.
    pub fn add_required<R: Default + Send + Sync + 'static>(
        &mut self,
        component_id: ComponentTypeId,
        name: &'static str,
        removal_policy: RemovalPolicy,
    ) -> bool {
        let Some(info) = self.get_mut(component_id) else {
            return false;
        };
        info.add_required::<R>(name, removal_policy);
        true
    }

    /// Add a dynamically identified required component to an existing
    /// registration.
    ///
    /// Returns `false` if `component_id` is not registered. Call
    /// [`Self::rebuild_required_by`] after all requirements are installed.
    ///
    /// # Safety
    ///
    /// If `default_fn` is present, every successful call must append exactly
    /// one complete, valid, owned value of the representation registered for
    /// `required_id`. That representation must be `Send + Sync + 'static`.
    #[allow(clippy::type_complexity)]
    pub unsafe fn add_required_by_id(
        &mut self,
        component_id: ComponentTypeId,
        required_id: ComponentTypeId,
        name: &'static str,
        default_fn: Option<Arc<dyn Fn(&mut Vec<u8>) + Send + Sync>>,
        removal_policy: RemovalPolicy,
    ) -> bool {
        let Some(info) = self.get_mut(component_id) else {
            return false;
        };
        unsafe {
            info.add_required_by_id(required_id, name, default_fn, removal_policy);
        }
        true
    }

    /// Register `T` if it has not been registered yet; otherwise return the
    /// existing id. Safe to call multiple times with the same type.
    pub fn get_or_register<T: Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let id = ComponentTypeId::of::<T>();
        if self.by_type.contains_key(&id) {
            return id;
        }
        self.register::<T>(name)
    }

    /// Register a component under a dynamic id if not already registered;
    /// otherwise return the existing id after checking its layout.
    ///
    /// # Panics
    ///
    /// Panics if `id` was not issued by [`ComponentTypeId::next_dynamic`], if
    /// an existing registration uses a different layout, or if newly supplied
    /// glue was built for a different layout.
    pub fn get_or_register_by_id(
        &mut self,
        id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
        name: &'static str,
    ) -> ComponentTypeId {
        assert!(
            id.is_dynamic(),
            "component id {} is not a dynamic id: register_by_id accepts only ids from ComponentTypeId::next_dynamic",
            id.0
        );
        if self.by_type.contains_key(&id) {
            assert_eq!(
                self.get(id).expect("component was just found").layout,
                layout,
                "component '{name}' is already registered with a different layout"
            );
            return id;
        }
        self.register_by_id(id, layout, drop_fn, clone_fn, name)
    }

    /// Register a `Clone + Send + Sync + 'static` component type, storing a
    /// `clone_fn` so that `World::snapshot()` can deep-clone its columns.
    ///
    /// # Panics
    ///
    /// Panics if `T` has already been registered with this registry.
    pub fn register_clone<T: Clone + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let info = ComponentInfo::of_clone::<T>(name);
        let id = info.type_id;

        if self.by_type.contains_key(&id) {
            panic!(
                "component type '{}' (id={}) is already registered",
                name, id.0
            );
        }

        let index = self.infos.len();
        self.infos.push(info);
        self.by_type.insert(id, index);
        id
    }

    /// Register a `Clone + Send + Sync + 'static` component type if not already
    /// registered; otherwise return the existing id. Safe to call multiple
    /// times.
    pub fn get_or_register_clone<T: Clone + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let id = ComponentTypeId::of::<T>();
        if self.by_type.contains_key(&id) {
            return id;
        }
        self.register_clone::<T>(name)
    }

    /// Rebuild the `required_by` reverse map from all registered components.
    /// Call this after adding requirements to component infos.
    pub fn rebuild_required_by(&mut self) {
        self.required_by.clear();
        for info in &self.infos {
            for req in &info.required_components {
                self.required_by
                    .entry(req.type_id)
                    .or_default()
                    .push(info.type_id);
            }
        }
    }

    /// Return which component types require `id` as a dependency.
    pub fn required_by(&self, id: ComponentTypeId) -> &[ComponentTypeId] {
        self.required_by.get(&id).map_or(&[], |v| v.as_slice())
    }

    /// Iterate over all registered component infos.
    pub fn iter(&self) -> impl Iterator<Item = &ComponentInfo> {
        self.infos.iter()
    }
}

impl Default for ComponentRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
