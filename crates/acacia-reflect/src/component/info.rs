use std::alloc::Layout;
use std::ptr;
use std::sync::Arc;

use super::{CloneFn, ComponentTypeId, DropFn};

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
