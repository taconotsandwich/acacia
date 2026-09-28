use alloc::vec::Vec;
use core::alloc::Layout;

use super::{CloneFn, ComponentInfo, ComponentTypeId, DropFn, RemovalPolicy, RequiredDefaultFn};
use crate::collections::HashMap;

// ---------------------------------------------------------------------------
// ComponentRegistry
// ---------------------------------------------------------------------------

/// A registry that maps `ComponentTypeId` values to their `ComponentInfo`.
///
/// This is the single source of truth for which component types are known to
/// the engine at runtime. Typically there is one registry per `World`.
#[derive(Clone)]
pub struct ComponentRegistry {
    pub(super) infos: Vec<ComponentInfo>,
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
            enableable: false,
            type_id: id,
            layout,
            drop_fn,
            clone_supported: clone_fn.is_some(),
            clone_fn,
            name,
            byte_accessible: true,
            required_components: Vec::new(),
        });
        self.by_type.insert(id, index);
        id
    }

    pub fn register_typed_by_id<T: Clone + Send + Sync + 'static>(
        &mut self,
        id: ComponentTypeId,
        name: &'static str,
    ) -> ComponentTypeId {
        assert!(
            id.is_dynamic(),
            "typed dynamic registration requires a dynamic id"
        );
        assert!(
            !self.by_type.contains_key(&id),
            "component type '{name}' (id={}) is already registered",
            id.0
        );
        let mut info = ComponentInfo::of_clone::<T>(name);
        info.type_id = id;
        let index = self.infos.len();
        self.infos.push(info);
        self.by_type.insert(id, index);
        id
    }

    /// Record the capability after typed registration has checked its trait.
    pub fn register_enableable<T: super::EnableableComponent>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let id = self.get_or_register::<T>(name);
        self.get_mut(id)
            .expect("component was just registered")
            .enableable = true;
        id
    }

    pub fn register_clonable_enableable<T: super::EnableableComponent + Clone>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let id = self.get_or_register_clone::<T>(name);
        self.get_mut(id)
            .expect("component was just registered")
            .enableable = true;
        id
    }

    /// Dynamic types have no Rust capability trait; their registration declares it.
    pub fn register_dynamic_enablement(&mut self, id: ComponentTypeId) {
        assert!(
            id.is_dynamic(),
            "dynamic enablement cannot change a Rust component's capability"
        );
        self.get_mut(id)
            .expect("dynamic component must be registered")
            .enableable = true;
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
    /// A `None` default makes the requirement removal-only. A default that
    /// produces another type panics when materialized into storage.
    pub fn add_required_by_id(
        &mut self,
        component_id: ComponentTypeId,
        required_id: ComponentTypeId,
        name: &'static str,
        default_fn: Option<RequiredDefaultFn>,
        removal_policy: RemovalPolicy,
    ) -> bool {
        let Some(info) = self.get_mut(component_id) else {
            return false;
        };
        info.add_required_by_id(required_id, name, default_fn, removal_policy);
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
