//! The identity seams: host-issued component ids and host-issued resource and
//! event identities, all resolved by *name*.
//!
//! # Why not `ComponentTypeId::of::<T>()`
//!
//! [`ComponentTypeId::of`] is backed by process-global statics (a `OnceLock`
//! map plus an atomic counter). A *plugin* cdylib links its own copy of those
//! statics, so a plugin-side `of::<T>()` would mint ids that conflict with the
//! host's. A [`ScriptCtx`](super::ScriptCtx) therefore never calls it. Instead
//! it resolves each component type through the **host** by the type's
//! [`Component::name`], which is process-global data (the name the host
//! registered the column under), and caches the host-issued
//! [`ComponentTypeId`] per Rust type in a plugin-local map.
//!
//! # Uniform over engine and script components
//!
//! The lookup is a single scan of the host's component registry for the entry
//! whose `name` equals `T::name()`. That covers **engine** components (whose
//! `#[derive(Component)]` name is the bare type ident, e.g. `"Parent"`,
//! `"Transform3D"`) and **Rust script structs** identically: a script
//! struct also `impl`s [`Component`] (emitted by `#[script]`) with the same
//! name the host registered its dynamic column under (`<crate>::<Ident>`). The
//! two name spaces never collide, so one scan serves both.
//!
//! The cache key is `core::any::TypeId::of::<T>()` - a *plugin-local* per-type
//! id used only as a map key, never as cross-boundary component identity, so it
//! is immune to the landmine above.
//!
//! # Resources have the same landmine, and the same seam
//!
//! `TypeId` is process-global only within one compilation graph, so the world's
//! `TypeId`-keyed resource map cannot be driven from a plugin either: a
//! plugin-side `World::get_resource::<R>()` misses and every resource reads back
//! absent. [`ResourceIds`] closes that hole the same way - resolve `R` to its
//! canonical [`resource_name`](crate::access::resource_name) and look that name
//! up in the host's [`ResourceAccessRegistry`], which answers with the host's own
//! [`TypeId`] and layout for `R`. Only then is the value borrowed out of the
//! world, by [`read_resource`](crate::access::read_resource) or
//! [`write_resource`](crate::access::write_resource).
//!
//! # Events, third time
//!
//! Event queues are `TypeId`-keyed too - they are a *field* of the world rather
//! than a resource, but the identity problem is identical, so [`EventIds`] is the
//! same shape as [`ResourceIds`]: canonical [`event_name`](crate::access::event_name),
//! host [`EventAccessRegistry`] lookup, then
//! [`read_event_stream`](crate::access::read_event_stream).
//!
//! [`ScriptSeams`] carries all three resolvers, and is what a
//! [`ScriptCtx`](super::ScriptCtx) points at for a whole dispatch pass.

use alloc::sync::Arc;
use core::any::TypeId;
use core::cell::{Cell, RefCell};
use core::mem::{align_of, size_of};

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{Component, ComponentRegistry, ComponentTypeId, Event, Resource};

use crate::access::{
    EventAccessRegistry, EventAccessor, ResourceAccessRegistry, ResourceAccessor, event_name, resource_name,
};
use crate::ctx::{ApplicationSeam, AssetSeam, CommandSeam, DebugSeam, PersistenceSeam, SettingsSeam};

/// Resolves a Rust component type to its host-issued [`ComponentTypeId`] by
/// component name, caching the result per Rust type.
///
/// One [`ComponentIds`] is threaded (by pointer) through a
/// [`ScriptCtx`](super::ScriptCtx) for the whole of a dispatch; its cache lives
/// as long as the resolver, so a type is scanned from the registry at most once
/// after it first appears. Read accessors resolve through a shared `&self`, so
/// the cache uses interior mutability.
pub struct ComponentIds {
    /// Positive resolutions only: `TypeId::of::<T>()` -> host component id. A
    /// miss is never cached, so a type registered *after* a failed lookup is
    /// found on the next attempt.
    cache: RefCell<HashMap<TypeId, ComponentTypeId>>,
    /// Number of registry scans performed (one per type on first success, plus
    /// one per attempt for a still-unregistered type). Exposed via [`scans`]
    /// so tests can prove the seam is hit at most once per resolved type.
    ///
    /// [`scans`]: ComponentIds::scans
    scans: Cell<u32>,
}

impl ComponentIds {
    /// A fresh, empty resolver.
    pub fn new() -> Self {
        Self {
            cache: RefCell::new(HashMap::new()),
            scans: Cell::new(0),
        }
    }

    /// Resolve `T`'s host component id against `registry` by name on a cache
    /// miss, caching a success. Returns `None` if no column is registered under
    /// `T::name()`.
    ///
    /// The registry is the only thing name resolution needs, so this takes it
    /// directly rather than a `&World`: the declared-access context projects the
    /// registry out of a `WorldAccess` (no `&World`), while the exclusive
    /// context passes `world.component_registry()` - both hit the same seam.
    pub(crate) fn resolve_in<T: Component>(&self, registry: &ComponentRegistry) -> Option<ComponentTypeId> {
        let key = TypeId::of::<T>();
        // Release the borrow before the miss path (which takes a mutable one).
        let cached = self.cache.borrow().get(&key).copied();
        if let Some(id) = cached {
            return Some(id);
        }

        // Cache miss: this is the one place the host registry is scanned. Count
        // it so tests can assert the seam is touched at most once per type.
        self.scans.set(self.scans.get().saturating_add(1));
        let name = T::name();
        let info = registry.iter().find(|info| info.name == name)?;
        // The name matched, so the host will hand back a column this side casts
        // to `&mut T`. A layout disagreement here means this compilation graph
        // was built from different engine sources than the host - going on
        // would be memory corruption, so fail loudly instead (the dispatcher's
        // unwind boundary catches this, logs it, and skips the script).
        let (size, align) = (size_of::<T>(), align_of::<T>());
        assert!(
            info.layout.size() == size && info.layout.align() == align,
            "component `{name}` resolves with layout size {}/align {} on this side but the \
             host registered it with size {}/align {}: the plugin was built against different \
             engine sources; rebuild it against the running engine",
            size,
            align,
            info.layout.size(),
            info.layout.align(),
        );
        let id = info.type_id;
        self.cache.borrow_mut().insert(key, id);
        Some(id)
    }

    /// The number of registry scans performed so far. A type is scanned once on
    /// its first successful resolution and never again; an unregistered type is
    /// re-scanned on every attempt until it appears.
    pub fn scans(&self) -> u32 {
        self.scans.get()
    }
}

impl Default for ComponentIds {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolves a Rust resource type to the host's [`ResourceAccessor`] for it by
/// canonical name, caching the result per Rust type.
///
/// The mirror of [`ComponentIds`] on the resource axis, and threaded the same
/// way: one lives for a whole dispatch pass inside a [`ScriptSeams`], read
/// through a shared `&self`, so the cache uses interior mutability.
///
/// A resource the host has **not** exposed resolves to `None` and reads back as
/// absent. That is the honest answer rather than a silent divergence: an
/// unexposed resource has no cross-boundary identity at all, so a plugin could
/// never reach it, and an in-process script must not appear to.
pub struct ResourceIds {
    /// The host's allowlist. Shared (`Arc`) because a declared parallel node owns
    /// its own handle and rebuilds seams per pass on a worker thread.
    registry: Arc<ResourceAccessRegistry>,
    /// Positive resolutions only: plugin-local `TypeId::of::<R>()` -> the host
    /// accessor. A miss is never cached, so a resource exposed *after* a failed
    /// lookup is found on the next attempt.
    cache: RefCell<HashMap<TypeId, ResourceAccessor>>,
    /// Number of allowlist lookups performed, for the same reason
    /// [`ComponentIds::scans`] exists: a test can prove the seam is hit at most
    /// once per resolved type.
    lookups: Cell<u32>,
}

impl ResourceIds {
    /// A fresh resolver over the host allowlist `registry`.
    pub fn new(registry: Arc<ResourceAccessRegistry>) -> Self {
        Self {
            registry,
            cache: RefCell::new(HashMap::new()),
            lookups: Cell::new(0),
        }
    }

    /// Resolve `R` to the host's accessor by canonical name on a cache miss,
    /// caching a success. `None` when the host has not exposed `R`.
    pub(crate) fn resolve<R: Resource>(&self) -> Option<ResourceAccessor> {
        let key = TypeId::of::<R>();
        // Release the borrow before the miss path (which takes a mutable one).
        let cached = self.cache.borrow().get(&key).copied();
        if let Some(accessor) = cached {
            return Some(accessor);
        }

        self.lookups.set(self.lookups.get().saturating_add(1));
        let name = resource_name::<R>();
        let accessor = self.registry.resolve(name)?;
        // The name matched, so this side is about to borrow the host's slot as
        // `R`. A layout disagreement means this compilation graph was built from
        // different engine sources than the host, and the name now points at a
        // different type - fail loudly instead of reading the wrong one (the
        // dispatcher's unwind boundary catches this, logs it, and skips the
        // script).
        let (size, align) = (size_of::<R>(), align_of::<R>());
        assert!(
            accessor.size() == size && accessor.align() == align,
            "resource `{name}` resolves with layout size {}/align {} on this side but the \
             host exposed it with size {}/align {}: the plugin was built against different \
             engine sources; rebuild it against the running engine",
            size,
            align,
            accessor.size(),
            accessor.align(),
        );
        self.cache.borrow_mut().insert(key, accessor);
        Some(accessor)
    }

    /// The number of allowlist lookups performed so far. A resource is looked up
    /// once on its first successful resolution and never again; an unexposed
    /// resource is re-looked-up on every attempt.
    pub fn lookups(&self) -> u32 {
        self.lookups.get()
    }
}

impl Default for ResourceIds {
    fn default() -> Self {
        Self::new(Arc::new(ResourceAccessRegistry::new()))
    }
}

/// Resolves a Rust event type to the host's [`EventAccessor`] for it by canonical
/// name, caching the result per Rust type.
///
/// The event twin of [`ResourceIds`], for the same reason and with the same
/// caching: a world's event map is `TypeId`-keyed, so a plugin-side
/// `World::read_events::<E>()` misses and every stream reads back empty. An event
/// the host has not exposed resolves to `None` and reads back as an empty
/// stream - the honest answer, since it has no cross-boundary identity at all.
pub struct EventIds {
    /// The host's allowlist, shared (`Arc`) with the registry it came from.
    registry: Arc<EventAccessRegistry>,
    /// Positive resolutions only: plugin-local `TypeId::of::<E>()` -> the host
    /// accessor. A miss is never cached.
    cache: RefCell<HashMap<TypeId, EventAccessor>>,
    /// Number of allowlist lookups performed, so a test can prove the seam is hit
    /// at most once per resolved type.
    lookups: Cell<u32>,
}

impl EventIds {
    /// A fresh resolver over the host allowlist `registry`.
    pub fn new(registry: Arc<EventAccessRegistry>) -> Self {
        Self {
            registry,
            cache: RefCell::new(HashMap::new()),
            lookups: Cell::new(0),
        }
    }

    /// Resolve `E` to the host's accessor by canonical name on a cache miss,
    /// caching a success. `None` when the host has not exposed `E`.
    pub(crate) fn resolve<E: Event>(&self) -> Option<EventAccessor> {
        let key = TypeId::of::<E>();
        // Release the borrow before the miss path (which takes a mutable one).
        let cached = self.cache.borrow().get(&key).copied();
        if let Some(accessor) = cached {
            return Some(accessor);
        }

        self.lookups.set(self.lookups.get().saturating_add(1));
        let name = event_name::<E>();
        let accessor = self.registry.resolve(name)?;
        // Same handshake as the component and resource seams: this side is
        // about to borrow the host's queue as `[E]`, so a layout disagreement
        // means the name points at a different element type - fail loudly
        // (caught, logged, and the script skipped at the dispatcher's unwind
        // boundary).
        let (size, align) = (size_of::<E>(), align_of::<E>());
        assert!(
            accessor.size() == size && accessor.align() == align,
            "event `{name}` resolves with layout size {}/align {} on this side but the \
             host exposed it with size {}/align {}: the plugin was built against different \
             engine sources; rebuild it against the running engine",
            size,
            align,
            accessor.size(),
            accessor.align(),
        );
        self.cache.borrow_mut().insert(key, accessor);
        Some(accessor)
    }

    /// The number of allowlist lookups performed so far. An event is looked up
    /// once on its first successful resolution and never again; an unexposed
    /// event is re-looked-up on every attempt.
    pub fn lookups(&self) -> u32 {
        self.lookups.get()
    }
}

impl Default for EventIds {
    fn default() -> Self {
        Self::new(Arc::new(EventAccessRegistry::new()))
    }
}

/// The host identity seams a [`ScriptCtx`](super::ScriptCtx) resolves through for
/// one dispatch pass.
///
/// A `ScriptCtx` points at one of these instead of carrying the resolvers
/// separately, so every axis crosses the plugin boundary through a single
/// pointer. Build one per pass (the resolvers are interior-mutable, hence not
/// shared between concurrently-running passes) and keep it alive for every
/// context built from it.
pub struct ScriptSeams {
    components: ComponentIds,
    resources: ResourceIds,
    events: EventIds,
    commands: CommandSeam,
    assets: AssetSeam,
    persistence: PersistenceSeam,
    debug: DebugSeam,
    settings: SettingsSeam,
    application: ApplicationSeam,
}

impl ScriptSeams {
    /// Fresh seams resolving through the host allowlists `resources` and
    /// `events`.
    pub fn new(resources: Arc<ResourceAccessRegistry>, events: Arc<EventAccessRegistry>) -> Self {
        Self {
            components: ComponentIds::new(),
            resources: ResourceIds::new(resources),
            events: EventIds::new(events),
            commands: CommandSeam::local(),
            assets: AssetSeam::default(),
            persistence: PersistenceSeam::default(),
            debug: DebugSeam::default(),
            settings: SettingsSeam::default(),
            application: ApplicationSeam::default(),
        }
    }

    /// Point the structural verbs at `commands` instead of this image's own
    /// command queue.
    ///
    /// The host calls this on the seams it hands a plugin, so the plugin's
    /// `ScriptCtx` enqueues into the queue the host will actually flush. Left
    /// alone, seams route to the building image's own queue, which is right for
    /// every in-process dispatch.
    pub fn with_commands(mut self, commands: CommandSeam) -> Self {
        self.commands = commands;
        self
    }

    /// Point the asset operations at `assets` instead of this image's own asset
    /// handle table.
    ///
    /// The host calls this on the seams it hands a plugin, so the plugin's
    /// `ScriptCtx` allocates and resolves handles in the table the host will
    /// actually read. Left alone, seams route to the building image's own table,
    /// which is right for every in-process dispatch - and, in a build without
    /// the `assets` feature, to no table at all.
    pub fn with_assets(mut self, assets: AssetSeam) -> Self {
        self.assets = assets;
        self
    }

    /// Point the save and options operations at `persistence`, the seam of the
    /// image that owns the world's persistence store. Left alone, seams reach
    /// no store.
    pub fn with_persistence(mut self, persistence: PersistenceSeam) -> Self {
        self.persistence = persistence;
        self
    }

    /// Point [`Debug`](super::Debug) lines at `debug` instead of this image's
    /// own log path. Left alone, seams write where this image logs, and in a
    /// build without the `assets` feature nowhere.
    pub fn with_debug(mut self, debug: DebugSeam) -> Self {
        self.debug = debug;
        self
    }

    /// Point [`ProjectSettings`](super::ProjectSettings) lookups at `settings`
    /// instead of this image's own world resource lookup.
    pub fn with_settings(mut self, settings: SettingsSeam) -> Self {
        self.settings = settings;
        self
    }

    /// Point [`Application`](super::Application) payload-directory and URL
    /// operations at `application`.
    pub fn with_application(mut self, application: ApplicationSeam) -> Self {
        self.application = application;
        self
    }

    /// The component-id resolver.
    pub fn components(&self) -> &ComponentIds {
        &self.components
    }

    /// The resource-accessor resolver.
    pub fn resources(&self) -> &ResourceIds {
        &self.resources
    }

    /// The event-accessor resolver.
    pub fn events(&self) -> &EventIds {
        &self.events
    }

    /// The structural-command seam: the image that owns the deferred queue
    /// these seams enqueue into.
    pub fn commands(&self) -> &CommandSeam {
        &self.commands
    }

    /// The asset seam: the image that owns the asset handle table these seams
    /// load, resolve and read through.
    pub fn assets(&self) -> &AssetSeam {
        &self.assets
    }

    /// The persistence seam: the image that owns the save and options store
    /// these seams write through.
    pub fn persistence(&self) -> &PersistenceSeam {
        &self.persistence
    }

    /// The debug seam: the image whose log path [`Debug`](super::Debug) lines
    /// are written through.
    pub fn debug(&self) -> &DebugSeam {
        &self.debug
    }

    /// The settings seam: the image whose [`ProjectSettingsTables`](acacia_app::ProjectSettingsTables)
    /// resource [`ProjectSettings`](super::ProjectSettings) reads through.
    pub fn settings(&self) -> &SettingsSeam {
        &self.settings
    }

    /// The application seam: process payload paths and external URL opening.
    pub fn application(&self) -> &ApplicationSeam {
        &self.application
    }
}

impl Default for ScriptSeams {
    /// Seams over **empty** resource and event allowlists: components resolve
    /// normally, no resource or event does. For dispatch paths and tests that
    /// touch neither.
    fn default() -> Self {
        Self {
            components: ComponentIds::new(),
            resources: ResourceIds::default(),
            events: EventIds::default(),
            commands: CommandSeam::local(),
            assets: AssetSeam::default(),
            persistence: PersistenceSeam::default(),
            debug: DebugSeam::default(),
            settings: SettingsSeam::default(),
            application: ApplicationSeam::default(),
        }
    }
}
