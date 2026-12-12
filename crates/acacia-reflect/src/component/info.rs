use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::any::Any;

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
    /// Produces a typed default value. `None` makes this requirement
    /// removal-only.
    pub default_fn: Option<RequiredDefaultFn>,
    pub removal_policy: RemovalPolicy,
}

pub type RequiredDefaultFn = Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + Send + Sync>;

// ---------------------------------------------------------------------------
// Clone behaviour
// ---------------------------------------------------------------------------

/// What cloning an entity does with one of its components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneBehavior {
    /// The copy gets a clone of the value.
    Copy,
    /// The copy does not get the component.
    Skip,
    /// The copy leaves out the entity that holds the component, with its
    /// subtree; cloning that entity itself is refused.
    SkipEntity,
    /// Cloning a subtree that holds the component is refused.
    Never,
}

// ---------------------------------------------------------------------------
// ComponentInfo
// ---------------------------------------------------------------------------

/// Metadata about a single component type: memory layout, drop glue, clone
/// glue, and a human-readable name.
#[derive(Clone)]
pub struct ComponentInfo {
    /// Whether this type supports independently disabling an instance.
    pub(crate) enableable: bool,
    pub type_id: ComponentTypeId,
    pub layout: Layout,
    /// Byte drop glue for byte-accessible registrations. Typed components
    /// always set this to `None`.
    pub drop_fn: Option<DropFn>,
    /// Byte clone glue for byte-accessible registrations. Typed components
    /// always set this to `None`.
    pub clone_fn: Option<CloneFn>,
    /// What cloning an entity does with this component. A byte component
    /// is copied when it has clone glue and refused without it.
    pub clone_behavior: CloneBehavior,
    pub name: &'static str,
    /// Whether callers may copy this component's complete byte representation.
    /// This is enabled only for components registered through the dynamic path.
    pub byte_accessible: bool,
    /// Components that must be present on any entity that has this component.
    pub required_components: Vec<RequiredComponent>,
}

impl ComponentInfo {
    pub fn is_enableable(&self) -> bool {
        self.enableable
    }

    /// Build a `ComponentInfo` from the concrete type `T` and the clone
    /// behaviour it declares. Typed components carry no byte glue.
    pub fn of<T: Send + Sync + 'static>(name: &'static str, clone_behavior: CloneBehavior) -> Self {
        ComponentInfo {
            enableable: false,
            type_id: ComponentTypeId::of::<T>(),
            layout: Layout::new::<T>(),
            drop_fn: None,
            clone_fn: None,
            clone_behavior,
            name,
            byte_accessible: false,
            required_components: Vec::new(),
        }
    }

    /// Declare that this component requires `R` with a default value.
    #[allow(clippy::type_complexity)]
    pub fn add_required<R: Default + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
        removal_policy: RemovalPolicy,
    ) -> &mut Self {
        let type_id = ComponentTypeId::of::<R>();
        let default_fn: RequiredDefaultFn = Arc::new(|| Box::new(R::default()));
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
    /// A `None` default makes the requirement removal-only. A default that
    /// produces another type panics when materialized into storage.
    pub fn add_required_by_id(
        &mut self,
        type_id: ComponentTypeId,
        name: &'static str,
        default_fn: Option<RequiredDefaultFn>,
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
