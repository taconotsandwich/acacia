use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_ui_api::UIDocumentInstanceId;

use super::MountedUIInstance;

/// What one mounted canvas settled on at the end of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UISettledMark {
    pub(crate) canvas: Entity,
    pub(crate) instance: UIDocumentInstanceId,
    pub(crate) generation: u32,
    pub(crate) box_moves: u64,
    pub(crate) focused: Option<Entity>,
    pub(crate) mount: Option<crate::UICanvasMount>,
    pub(crate) window: acacia_window::WindowId,
    pub(crate) frame: Option<([f32; 4], (f32, f32))>,
}

/// The mounted documents of every canvas in a world.
pub struct UIDocumentStore {
    canvases: BTreeMap<Entity, Box<MountedUIInstance>>,
    pub(crate) dispatch_queue: Arc<crate::action_events::dispatch::DispatchQueue>,
    pub(crate) accessibility_ids: crate::systems::accessibility::AccessibilityNodeIds,
    pub(crate) settled_marks: Vec<UISettledMark>,
}

impl Resource for UIDocumentStore {}

impl UIDocumentStore {
    pub fn new() -> Self {
        Self {
            canvases: BTreeMap::new(),
            dispatch_queue: Default::default(),
            accessibility_ids: crate::systems::accessibility::AccessibilityNodeIds::new(),
            settled_marks: Vec::new(),
        }
    }

    pub fn get(&self, entity: Entity) -> Option<&MountedUIInstance> {
        self.canvases.get(&entity).map(Box::as_ref)
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut MountedUIInstance> {
        self.canvases.get_mut(&entity).map(Box::as_mut)
    }

    pub fn canvas_entities(&self) -> Vec<Entity> {
        self.canvases.keys().copied().collect()
    }

    /// Insert a mounted instance directly into the store. Callers replacing an
    /// existing instance should prefer [`Self::mount`] so previous ECS element
    /// entities are despawned cleanly.
    pub fn insert(&mut self, entity: Entity, mut state: MountedUIInstance) -> Option<MountedUIInstance> {
        state.dispatch_queue = Arc::clone(&self.dispatch_queue);
        if self.canvases.get(&entity).is_some_and(|old| old.root() != state.root()) {
            self.accessibility_ids.retire_canvas(entity);
        }
        self.canvases.insert(entity, Box::new(state)).map(|boxed| *boxed)
    }

    /// Mount `state` onto `entity`, despawning any previous mounted document on
    /// `entity` first.
    pub fn mount(world: &mut World, entity: Entity, state: MountedUIInstance) {
        let previous = world
            .get_resource_mut::<Self>()
            .and_then(|mut store| store.remove(entity));
        if let Some(old) = previous {
            old.unmount(world);
        }
        if let Some(mut store) = world.get_resource_mut::<Self>() {
            store.insert(entity, state);
        }
    }

    /// Unmount `entity`, removing its instance from the store and despawning
    /// its ECS element and text entities.
    pub fn unmount(world: &mut World, entity: Entity) -> bool {
        let removed = world
            .get_resource_mut::<Self>()
            .and_then(|mut store| store.remove(entity));
        if let Some(instance) = removed {
            instance.unmount(world);
            if world.is_alive(entity) {
                world.remove_component::<crate::components::UICanvasBindings>(entity);
                world.remove_component::<crate::components::UICanvasCollections>(entity);
            }
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, entity: Entity) -> Option<MountedUIInstance> {
        self.accessibility_ids.retire_canvas(entity);
        self.canvases.remove(&entity).map(|boxed| *boxed)
    }

    /// Temporarily check out `canvas`'s mounted instance so a pass may mutate
    /// both `world` and the instance while keeping other canvases in the store.
    pub fn with_instance_mut<R>(
        world: &mut World,
        canvas: Entity,
        f: impl FnOnce(&mut World, &mut MountedUIInstance) -> R,
    ) -> Option<R> {
        let mut instance = world.get_resource_mut::<Self>()?.canvases.remove(&canvas)?;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(world, &mut instance)));
        if let Some(mut store) = world.get_resource_mut::<Self>() {
            store.canvases.insert(canvas, instance);
        }
        match result {
            Ok(value) => Some(value),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// Run `f` for every mounted canvas in deterministic entity order, checking
    /// each instance out so `f` has simultaneous `&mut World` and
    /// `&mut MountedUIInstance`.
    pub fn for_each_instance_mut(world: &mut World, mut f: impl FnMut(&mut World, Entity, &mut MountedUIInstance)) {
        let canvases = world
            .get_resource::<Self>()
            .map(|store| store.canvas_entities())
            .unwrap_or_default();
        for canvas in canvases {
            Self::with_instance_mut(world, canvas, |world, instance| f(world, canvas, instance));
        }
    }

    /// Remove canvases failing `keep` and despawn their ECS element subtrees.
    pub fn retain_live(world: &mut World, mut keep: impl FnMut(Entity) -> bool) {
        let dropped: Vec<Entity> = world
            .get_resource::<Self>()
            .map(|store| store.canvases.keys().copied().filter(|&e| !keep(e)).collect())
            .unwrap_or_default();
        for canvas in dropped {
            Self::unmount(world, canvas);
        }
    }

    /// Remove a listener by its element and id from `world`'s
    /// [`acacia_events::EventListeners`].
    pub fn remove_event_listener(
        world: &mut World,
        element: Entity,
        listener: acacia_ui_api::UIListenerId,
    ) -> Result<bool, acacia_ui_api::UICommandError> {
        let entity = {
            let Some(store) = world.get_resource::<Self>() else {
                return Err(acacia_ui_api::UICommandError::UnknownElement);
            };
            let canvas = crate::presentation::element_owner(world, &store, element)?;
            let state = store.get(canvas).ok_or(acacia_ui_api::UICommandError::UnknownElement)?;
            state.resolve(world, element)?
        };
        Ok(crate::action_events::dispatch::remove_entity_listener(
            world, entity, listener,
        ))
    }

    /// Whether `listener` is installed on `element` of the instance mounted on
    /// `canvas`.
    pub fn owns_listener(
        world: &World,
        canvas: Entity,
        element: Entity,
        listener: acacia_ui_api::UIListenerId,
    ) -> bool {
        let Some(store) = world.get_resource::<Self>() else {
            return false;
        };
        let Some(state) = store.get(canvas) else {
            return false;
        };
        let Ok(entity) = state.resolve(world, element) else {
            return false;
        };
        crate::action_events::dispatch::has_entity_listener(world, entity, listener)
    }

    /// Remove every UI listener owned by `owner` (or only `instance`) across
    /// `world`'s [`acacia_events::EventListeners`].
    pub fn remove_listeners_of(world: &mut World, owner: acacia_ui_api::UIListenerHostKind, instance: Option<u64>) {
        crate::action_events::dispatch::remove_listeners_of(world, owner, instance);
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.canvases.contains_key(&entity)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Entity, &MountedUIInstance)> {
        self.canvases.iter().map(|(entity, boxed)| (entity, boxed.as_ref()))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Entity, &mut MountedUIInstance)> {
        self.canvases.iter_mut().map(|(entity, boxed)| (entity, boxed.as_mut()))
    }

    pub(crate) fn accessibility_parts_mut(
        &mut self,
    ) -> (
        &BTreeMap<Entity, Box<MountedUIInstance>>,
        &mut crate::systems::accessibility::AccessibilityNodeIds,
    ) {
        (&self.canvases, &mut self.accessibility_ids)
    }
}

impl Default for UIDocumentStore {
    fn default() -> Self {
        Self::new()
    }
}
