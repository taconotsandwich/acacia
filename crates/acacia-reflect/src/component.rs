use std::alloc::Layout;
use std::any::TypeId;
use std::cell::RefCell;
use std::cmp::Ordering as CmpOrdering;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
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
pub struct ComponentInfo {
    pub type_id: ComponentTypeId,
    pub layout: Layout,
    /// Raw drop function for the component. `None` when `T: !Drop` (i.e.,
    /// `std::mem::needs_drop::<T>()` returns `false`).
    pub drop_fn: Option<unsafe fn(*mut u8)>,
    /// Optional clone function. Given a pointer to a source value, writes a
    /// clone into the destination pointer. Both pointers cover
    /// `layout.size()` bytes. Set via `with_clone_fn` or
    /// `ComponentInfo::of_clone`.
    pub clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
    pub name: &'static str,
    /// Components that must be present on any entity that has this component.
    pub required_components: Vec<RequiredComponent>,
}

impl ComponentInfo {
    /// Build a `ComponentInfo` from the concrete type `T`.
    ///
    /// `clone_fn` is set to `None`; use `of_clone` when `T: Clone`.
    pub fn of<T: 'static>(name: &'static str) -> Self {
        let drop_fn: Option<unsafe fn(*mut u8)> = if std::mem::needs_drop::<T>() {
            Some(|ptr| unsafe { ptr::drop_in_place::<T>(ptr.cast::<T>()) })
        } else {
            None
        };

        ComponentInfo {
            type_id: ComponentTypeId::of::<T>(),
            layout: Layout::new::<T>(),
            drop_fn,
            clone_fn: None,
            name,
            required_components: Vec::new(),
        }
    }

    /// Build a `ComponentInfo` for a `Clone + 'static` type.
    ///
    /// Identical to `of` but also fills in `clone_fn`.
    pub fn of_clone<T: Clone + 'static>(name: &'static str) -> Self {
        let mut info = Self::of::<T>(name);
        info.clone_fn = Some(|src, dst| unsafe {
            let cloned = (*src.cast::<T>()).clone();
            ptr::write(dst.cast::<T>(), cloned);
        });
        info
    }

    /// Declare that this component requires `R` with a default value.
    #[allow(clippy::type_complexity)]
    pub fn add_required<R: Default + 'static>(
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
    #[allow(clippy::type_complexity)]
    pub fn add_required_by_id(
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
    pub fn register<T: 'static>(&mut self, name: &'static str) -> ComponentTypeId {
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

    /// Register a component using an explicit `ComponentTypeId` and layout,
    /// without a generic type parameter. Used for dynamically-allocated
    /// component types (e.g. script slots, field blobs).
    ///
    /// # Panics
    ///
    /// Panics if `id` has already been registered with this registry.
    pub fn register_by_id(
        &mut self,
        id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
        name: &'static str,
    ) -> ComponentTypeId {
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

    /// Look up `ComponentInfo` mutably by id.
    pub fn get_mut(&mut self, id: ComponentTypeId) -> Option<&mut ComponentInfo> {
        let &index = self.by_type.get(&id)?;
        self.infos.get_mut(index)
    }

    /// Register `T` if it has not been registered yet; otherwise return the
    /// existing id. Safe to call multiple times with the same type.
    pub fn get_or_register<T: 'static>(&mut self, name: &'static str) -> ComponentTypeId {
        let id = ComponentTypeId::of::<T>();
        if self.by_type.contains_key(&id) {
            return id;
        }
        self.register::<T>(name)
    }

    /// Register a component by explicit id if not already registered;
    /// otherwise return the existing id. Safe to call multiple times.
    pub fn get_or_register_by_id(
        &mut self,
        id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
        name: &'static str,
    ) -> ComponentTypeId {
        if self.by_type.contains_key(&id) {
            return id;
        }
        self.register_by_id(id, layout, drop_fn, clone_fn, name)
    }

    /// Register a `Clone + 'static` component type, storing a `clone_fn` so
    /// that `World::snapshot()` can deep-clone its columns.
    ///
    /// # Panics
    ///
    /// Panics if `T` has already been registered with this registry.
    pub fn register_clone<T: Clone + 'static>(&mut self, name: &'static str) -> ComponentTypeId {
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

    /// Register a `Clone + 'static` component type if not already registered;
    /// otherwise return the existing id. Safe to call multiple times.
    pub fn get_or_register_clone<T: Clone + 'static>(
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

impl Clone for ComponentRegistry {
    fn clone(&self) -> Self {
        let infos = self
            .infos
            .iter()
            .map(|info| ComponentInfo {
                type_id: info.type_id,
                layout: info.layout,
                drop_fn: info.drop_fn,
                clone_fn: info.clone_fn,
                name: info.name,
                required_components: info
                    .required_components
                    .iter()
                    .map(|req| RequiredComponent {
                        type_id: req.type_id,
                        name: req.name,
                        default_fn: req.default_fn.clone(),
                        removal_policy: req.removal_policy,
                    })
                    .collect(),
            })
            .collect();
        Self {
            infos,
            by_type: self.by_type.clone(),
            required_by: self.required_by.clone(),
        }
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
mod tests {
    use super::*;

    #[allow(dead_code)]
    struct Position {
        x: f32,
        y: f32,
    }

    #[allow(dead_code)]
    struct Velocity {
        dx: f32,
        dy: f32,
    }

    // A trivially-copyable, no-drop type.
    #[derive(Clone, Copy)]
    struct Tag;

    // A type with a non-trivial drop.
    #[allow(dead_code)]
    struct Owned(String);

    #[test]
    fn component_type_id_same_type_same_id() {
        let a = ComponentTypeId::of::<Position>();
        let b = ComponentTypeId::of::<Position>();
        assert_eq!(a, b);
    }

    #[test]
    fn component_type_id_cache_is_thread_consistent() {
        let main_id = ComponentTypeId::of::<Position>();
        let worker_id = std::thread::spawn(ComponentTypeId::of::<Position>)
            .join()
            .expect("worker thread should complete");

        assert_eq!(main_id, worker_id);
        assert_eq!(main_id, ComponentTypeId::of::<Position>());
    }

    #[test]
    fn component_type_id_different_types_different_ids() {
        let a = ComponentTypeId::of::<Position>();
        let b = ComponentTypeId::of::<Velocity>();
        assert_ne!(a, b);
    }

    #[test]
    fn registry_register_and_get_round_trip() {
        let mut reg = ComponentRegistry::new();
        let id = reg.register::<Position>("Position");

        let info = reg
            .get(id)
            .expect("registered component must be retrievable");
        assert_eq!(info.name, "Position");
        assert_eq!(info.type_id, id);
        assert_eq!(info.layout, Layout::new::<Position>());
    }

    #[test]
    #[should_panic(expected = "already registered")]
    fn registry_panics_on_double_register() {
        let mut reg = ComponentRegistry::new();
        reg.register::<Position>("Position");
        reg.register::<Position>("Position");
    }

    #[test]
    fn registry_get_or_register_is_idempotent() {
        let mut reg = ComponentRegistry::new();
        let id1 = reg.get_or_register::<Velocity>("Velocity");
        let id2 = reg.get_or_register::<Velocity>("Velocity");
        assert_eq!(id1, id2);

        // Only one entry should exist.
        assert_eq!(reg.infos.len(), 1);
    }

    #[test]
    fn registry_get_unknown_returns_none() {
        let reg = ComponentRegistry::new();
        // Use a type that was never registered in this specific registry.
        let id = ComponentTypeId::of::<Tag>();
        assert!(reg.get(id).is_none());
    }

    #[test]
    fn component_info_no_drop_for_copy_type() {
        let info = ComponentInfo::of::<Tag>("Tag");
        assert!(info.drop_fn.is_none(), "Tag needs no drop");
    }

    #[test]
    fn component_info_has_drop_for_owned_type() {
        let info = ComponentInfo::of::<Owned>("Owned");
        assert!(info.drop_fn.is_some(), "Owned has a non-trivial drop");
    }

    #[test]
    fn component_info_correct_layout() {
        let info = ComponentInfo::of::<Position>("Position");
        assert_eq!(info.layout, Layout::new::<Position>());
    }

    #[test]
    fn component_info_zero_size_layout() {
        let info = ComponentInfo::of::<Tag>("Tag");
        assert_eq!(info.layout.size(), 0);
    }

    #[test]
    fn next_dynamic_returns_unique_ids() {
        let a = ComponentTypeId::next_dynamic();
        let b = ComponentTypeId::next_dynamic();
        assert_ne!(a, b);
    }

    #[test]
    fn next_dynamic_does_not_collide_with_of() {
        let dyn_id = ComponentTypeId::next_dynamic();
        let static_id = ComponentTypeId::of::<Position>();
        assert_ne!(dyn_id, static_id);
    }

    #[test]
    fn register_by_id_round_trip() {
        let mut reg = ComponentRegistry::new();
        let id = ComponentTypeId::next_dynamic();
        let layout = Layout::new::<[u8; 24]>();
        reg.register_by_id(id, layout, None, None, "ScriptSlot");

        let info = reg
            .get(id)
            .expect("registered component must be retrievable");
        assert_eq!(info.name, "ScriptSlot");
        assert_eq!(info.type_id, id);
        assert_eq!(info.layout, layout);
    }

    #[test]
    #[should_panic(expected = "already registered")]
    fn register_by_id_panics_on_double() {
        let mut reg = ComponentRegistry::new();
        let id = ComponentTypeId::next_dynamic();
        let layout = Layout::new::<u64>();
        reg.register_by_id(id, layout, None, None, "Foo");
        reg.register_by_id(id, layout, None, None, "Foo");
    }

    #[test]
    fn get_or_register_by_id_is_idempotent() {
        let mut reg = ComponentRegistry::new();
        let id = ComponentTypeId::next_dynamic();
        let layout = Layout::new::<u64>();
        let id1 = reg.get_or_register_by_id(id, layout, None, None, "Bar");
        let id2 = reg.get_or_register_by_id(id, layout, None, None, "Bar");
        assert_eq!(id1, id2);
        assert_eq!(reg.infos.len(), 1);
    }

    // -----------------------------------------------------------------------
    // Requirement & removal policy tests
    // -----------------------------------------------------------------------

    #[derive(Default)]
    struct Transform3D {
        x: f32,
        y: f32,
        z: f32,
    }

    #[test]
    fn add_required_populates_field() {
        let mut info = ComponentInfo::of::<Position>("Camera");
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);

        assert_eq!(info.required_components.len(), 1);
        let req = &info.required_components[0];
        assert_eq!(req.type_id, ComponentTypeId::of::<Transform3D>());
        assert_eq!(req.name, "Transform3D");
        assert_eq!(req.removal_policy, RemovalPolicy::Prevent);
        assert!(req.default_fn.is_some());
    }

    #[test]
    fn add_required_by_id_populates_field() {
        let mut info = ComponentInfo::of::<Position>("Camera");
        let transform_id = ComponentTypeId::of::<Transform3D>();
        info.add_required_by_id(transform_id, "Transform3D", None, RemovalPolicy::Warn);

        assert_eq!(info.required_components.len(), 1);
        assert_eq!(info.required_components[0].type_id, transform_id);
        assert_eq!(
            info.required_components[0].removal_policy,
            RemovalPolicy::Warn
        );
        assert!(info.required_components[0].default_fn.is_none());
    }

    #[test]
    fn default_fn_writes_correct_bytes() {
        let mut info = ComponentInfo::of::<Position>("Camera");
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);

        let default_fn = info.required_components[0].default_fn.as_ref().unwrap();
        let mut buf = Vec::new();
        default_fn(&mut buf);

        assert_eq!(buf.len(), std::mem::size_of::<Transform3D>());
        let val = unsafe { &*(buf.as_ptr() as *const Transform3D) };
        assert_eq!(val.x, 0.0);
        assert_eq!(val.y, 0.0);
        assert_eq!(val.z, 0.0);
    }

    #[test]
    fn required_by_reverse_map() {
        let mut reg = ComponentRegistry::new();
        let transform_id = reg.register::<Transform3D>("Transform3D");
        let camera_id = reg.register::<Position>("Camera");

        reg.get_mut(camera_id).unwrap().add_required_by_id(
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Prevent,
        );
        reg.rebuild_required_by();

        assert_eq!(reg.required_by(transform_id), &[camera_id]);
        assert!(reg.required_by(camera_id).is_empty());
    }

    #[test]
    fn required_by_multiple_dependents() {
        let mut reg = ComponentRegistry::new();
        let transform_id = reg.register::<Transform3D>("Transform3D");
        let camera_id = reg.register::<Position>("Camera");
        let light_id = reg.register::<Velocity>("Light");

        reg.get_mut(camera_id).unwrap().add_required_by_id(
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Prevent,
        );
        reg.get_mut(light_id).unwrap().add_required_by_id(
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Prevent,
        );
        reg.rebuild_required_by();

        let dependents = reg.required_by(transform_id);
        assert_eq!(dependents.len(), 2);
        assert!(dependents.contains(&camera_id));
        assert!(dependents.contains(&light_id));
    }

    #[test]
    fn component_info_starts_with_empty_requirements() {
        let info = ComponentInfo::of::<Position>("Position");
        assert!(info.required_components.is_empty());
    }

    #[test]
    fn registry_clone_preserves_requirements() {
        let mut reg = ComponentRegistry::new();
        let transform_id = reg.register::<Transform3D>("Transform3D");
        let camera_id = reg.register::<Position>("Camera");

        reg.get_mut(camera_id).unwrap().add_required_by_id(
            transform_id,
            "Transform3D",
            None,
            RemovalPolicy::Cascade,
        );
        reg.rebuild_required_by();

        let cloned = reg.clone();
        let info = cloned.get(camera_id).unwrap();
        assert_eq!(info.required_components.len(), 1);
        assert_eq!(info.required_components[0].type_id, transform_id);
        assert_eq!(
            info.required_components[0].removal_policy,
            RemovalPolicy::Cascade
        );
        assert_eq!(cloned.required_by(transform_id), &[camera_id]);
    }
}
