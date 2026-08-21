//! The host's script-facing resource allowlist: canonical resource *names*
//! mapped to real host [`TypeId`]s and host-instantiated accessors. See the
//! parent module's docs for why resources resolve by name and why the registry
//! carries accessors, not just ids.

use alloc::borrow::ToOwned;
use alloc::string::String;
use core::any::TypeId;
use core::ffi::c_void;
use core::ptr::NonNull;

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{Resource, World, WorldAccess};

use super::base_type_name;

/// Reads the erased address of resource `R` out of a world, or `None` if it is
/// absent. The world is passed as an erased `*const World` so the signature is
/// pointer-only and identical on both sides of the plugin boundary.
///
/// # Safety
///
/// The pointer must address one live [`World`], and the caller must hold no
/// mutable reference to the same resource for the returned pointer's life.
pub type ResourceReadFn = unsafe extern "C" fn(world: *const c_void) -> Option<NonNull<u8>>;

/// Exclusive counterpart to [`ResourceReadFn`].
///
/// # Safety
///
/// The pointer must address one live [`World`], and the caller must hold no
/// other reference to the same resource for the returned pointer's life.
pub type ResourceWriteFn = unsafe extern "C" fn(world: *const c_void) -> Option<NonNull<u8>>;

/// One exposed resource's host-side identity: the real host [`TypeId`], the
/// host's layout for the type, and the two host-instantiated accessors a script
/// reaches the value through.
///
/// # Layout trust
///
/// The accessors hand back an **erased** address that the caller casts to its own
/// `&R` / `&mut R`. That is sound only because the host and a script plugin
/// compile the *same* `R` from the same source tree with the same toolchain, so
/// the struct layouts are identical. The registry carries the host's
/// [`size`](Self::size)/[`align`](Self::align) so that assumption is *checked*
/// where a declaration carries a layout claim (access resolution) and at first
/// runtime touch ([`ResourceIds::resolve`](crate::ctx::ResourceIds)), instead of
/// being silently trusted.
#[derive(Clone, Copy, Debug)]
pub struct ResourceAccessor {
    type_id: TypeId,
    size: usize,
    align: usize,
    read: ResourceReadFn,
    write: ResourceWriteFn,
}

impl ResourceAccessor {
    /// The resource's **host** [`TypeId`] - the identity the world's resource map
    /// and every resolved [`Access`](acacia_ecs::Access) are keyed by.
    pub fn type_id(&self) -> TypeId {
        self.type_id
    }

    /// The host's `size_of` for the resource type.
    pub fn size(&self) -> usize {
        self.size
    }

    /// The host's `align_of` for the resource type.
    pub fn align(&self) -> usize {
        self.align
    }

    /// The host-instantiated shared accessor.
    pub fn read_fn(&self) -> ResourceReadFn {
        self.read
    }

    /// The host-instantiated exclusive accessor.
    pub fn write_fn(&self) -> ResourceWriteFn {
        self.write
    }
}

/// Read `R` through a shared world view and without a `&Resources` mutable
/// borrow, so this is equally valid from an exclusive context and inside a
/// declared parallel window. Monomorphized wherever
/// [`ResourceAccessRegistry::register`] is called - the host - so `TypeId::of::<R>()`
/// inside the resource map is the host's.
///
/// # Safety
///
/// See [`ResourceReadFn`].
unsafe extern "C" fn read_resource<R: Resource>(world: *const c_void) -> Option<NonNull<u8>> {
    // SAFETY: the caller guarantees `world` addresses one live `World`.
    unsafe {
        let world = &*world.cast::<World>();
        WorldAccess::from_shared(world)
            .resources()
            .borrow::<R>()
            .map(|resource| NonNull::from(&*resource))
            .map(NonNull::cast)
    }
}

/// Exclusive counterpart to [`read_resource`].
///
/// # Safety
///
/// See [`ResourceWriteFn`].
unsafe extern "C" fn write_resource<R: Resource>(world: *const c_void) -> Option<NonNull<u8>> {
    // SAFETY: the caller guarantees `world` addresses one live `World`.
    // SAFETY: the caller guarantees no other reference to `R` is live. The
    // `&Resources` borrow is *shared* on purpose: `Resources` hands out per-slot
    // exclusive references through `&self`, so a concurrent worker holding a
    // different resource is not aliased.
    unsafe {
        let world = &*world.cast::<World>();
        WorldAccess::from_shared(world)
            .resources()
            .borrow_mut::<R>()
            .map(|mut resource| NonNull::from(&mut *resource))
            .map(NonNull::cast)
    }
}

/// The canonical script-facing name of resource type `R` (see
/// [`base_type_name`]).
pub fn resource_name<R: ?Sized>() -> &'static str {
    base_type_name::<R>()
}

/// A host-supplied allowlist mapping a resource's canonical *name* to its real
/// host identity and accessors ([`ResourceAccessor`]), so both declared
/// `resource_read`/`resource_write` names *and* a script's `cx.resource::<R>()`
/// resolve through one table.
///
/// The engine keys resources by [`TypeId`] alone and has no name registry, so the
/// host builds this from the concrete resource types it chooses to expose to
/// script access (a curated set that grows), registering each with
/// [`register`](Self::register). Resolution rejects any resource name that is not
/// present, which keeps resource access honest: only resources the host can
/// actually name resolve, and to their *real* ids - from a plugin exactly as from
/// the host image.
#[derive(Default, Clone, Debug)]
pub struct ResourceAccessRegistry {
    by_name: HashMap<String, ResourceAccessor>,
}

impl ResourceAccessRegistry {
    /// An empty registry (no resource names resolve).
    pub fn new() -> Self {
        Self::default()
    }

    /// Expose resource type `R` under its canonical [`resource_name`].
    ///
    /// Everything stored is computed *here*, on the host: the id is
    /// `TypeId::of::<R>()`, so it matches the id the world stores `R` under, the
    /// layout is the host's `size_of`/`align_of`, and both accessors are
    /// monomorphized in this crate's host copy, so they carry that same host id
    /// inside. Calling either from a plugin is an ordinary in-process indirect
    /// call.
    pub fn register<R: Resource>(&mut self) {
        self.by_name.insert(
            resource_name::<R>().to_owned(),
            ResourceAccessor {
                type_id: TypeId::of::<R>(),
                size: core::mem::size_of::<R>(),
                align: core::mem::align_of::<R>(),
                read: read_resource::<R>,
                write: write_resource::<R>,
            },
        );
    }

    /// Resolve a resource `name` to its host identity and accessors, or `None` if
    /// the name is not in the allowlist.
    pub fn resolve(&self, name: &str) -> Option<ResourceAccessor> {
        self.by_name.get(name).copied()
    }

    /// Number of exposed resource names.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether no resource names are exposed.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}
