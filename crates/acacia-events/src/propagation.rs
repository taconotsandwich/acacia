//! Reusable DOM-style capture/target/bubble propagation and listener slot storage.
//!
//! [`propagate`] walks an ancestor chain (outermost ancestor to target's parent),
//! the target itself (capture listeners then bubble listeners), and back up the
//! ancestor chain when the event bubbles. Under the `ecs` feature,
//! [`ancestor_chain`] collects ancestors along [`acacia_ecs::Parent`],
//! [`EventListeners`] stores entity-keyed listener slots with despawn cleanup
//! via [`install_entity_listener_cleanup`], and [`dispatch_on_parent_chain`]
//! dispatches an event through the propagation engine.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// Which phase of DOM propagation is delivering an event.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DispatchPhase {
    /// Travelling from the outermost ancestor toward the target.
    Capture = 0,
    /// Delivered on the target itself.
    Target = 1,
    /// Travelling from the target's parent back toward the outermost ancestor.
    Bubble = 2,
}

/// Mutable flags set by listeners while an event propagates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PropagationOutcome {
    /// A non-passive listener canceled a cancelable event's default action.
    pub default_prevented: bool,
    /// A listener stopped propagation after the current target finishes.
    pub propagation_stopped: bool,
    /// A listener stopped remaining listeners on the current target and path.
    pub immediate_propagation_stopped: bool,
}

impl PropagationOutcome {
    /// Cancel the default action when `cancelable` holds and `passive` is false.
    pub fn prevent_default(&mut self, cancelable: bool, passive: bool) {
        if cancelable && !passive {
            self.default_prevented = true;
        }
    }

    /// Finish listeners on the current node and skip further propagation steps.
    pub fn stop_propagation(&mut self) {
        self.propagation_stopped = true;
    }

    /// Skip all remaining listeners on the current node and further path steps.
    pub fn stop_immediate_propagation(&mut self) {
        self.propagation_stopped = true;
        self.immediate_propagation_stopped = true;
    }
}

/// Phase and lifetime flags for one registered listener.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ListenerOptions {
    /// Listen during the capture phase instead of the bubble phase.
    pub capture: bool,
    /// Promise never to call `prevent_default`.
    pub passive: bool,
    /// Automatically remove the listener before its first invocation.
    pub once: bool,
}

/// Monotonic, process-wide identifier for a registered listener slot.
///
/// Zero is reserved as an invalid sentinel and is never minted.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListenerId(u64);

static NEXT_LISTENER_ID: AtomicU64 = AtomicU64::new(1);

impl ListenerId {
    /// Mint a fresh non-zero listener identifier.
    pub fn mint() -> Self {
        Self(NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// Wrap a raw non-zero identifier, returning `None` for zero.
    pub const fn from_raw(raw: u64) -> Option<Self> {
        if raw == 0 { None } else { Some(Self(raw)) }
    }

    /// Raw non-zero identifier value.
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// One registered listener slot keyed on a target.
#[derive(Clone, Debug)]
pub struct ListenerSlot<C> {
    pub id: ListenerId,
    pub event_type: String,
    pub options: ListenerOptions,
    pub owner: u64,
    pub callback: C,
}

impl<C> ListenerSlot<C> {
    /// Whether this slot matches `event_type`.
    pub fn hears(&self, event_type: &str) -> bool {
        self.event_type == event_type
    }
}

/// Deterministic listener slot storage keyed by target `K`.
#[derive(Debug)]
pub struct ListenerSlots<K, C> {
    nodes: BTreeMap<K, Vec<ListenerSlot<C>>>,
}

impl<K, C> Default for ListenerSlots<K, C> {
    fn default() -> Self {
        Self { nodes: BTreeMap::new() }
    }
}

impl<K: Ord + Copy, C> ListenerSlots<K, C> {
    /// Empty listener table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Install a listener on `target` and return its minted [`ListenerId`].
    pub fn add(
        &mut self,
        target: K,
        event_type: impl Into<String>,
        options: ListenerOptions,
        owner: u64,
        callback: C,
    ) -> ListenerId {
        let id = ListenerId::mint();
        self.nodes.entry(target).or_default().push(ListenerSlot {
            id,
            event_type: event_type.into(),
            options,
            owner,
            callback,
        });
        id
    }

    /// Remove `id` from `target`, returning whether a slot was removed.
    pub fn remove(&mut self, target: K, id: ListenerId) -> bool {
        let Some(slots) = self.nodes.get_mut(&target) else {
            return false;
        };
        let Some(index) = slots.iter().position(|slot| slot.id == id) else {
            return false;
        };
        slots.remove(index);
        if slots.is_empty() {
            self.nodes.remove(&target);
        }
        true
    }

    /// Drop every listener slot attached to `target`.
    pub fn remove_target(&mut self, target: K) -> bool {
        self.nodes.remove(&target).is_some()
    }

    /// Drop every listener slot whose `owner` matches.
    pub fn remove_owner(&mut self, owner: u64) {
        self.nodes.retain(|_, slots| {
            slots.retain(|slot| slot.owner != owner);
            !slots.is_empty()
        });
    }

    /// Drop every listener slot satisfying `predicate`.
    pub fn remove_where(&mut self, mut predicate: impl FnMut(&ListenerSlot<C>) -> bool) {
        self.nodes.retain(|_, slots| {
            slots.retain(|slot| !predicate(slot));
            !slots.is_empty()
        });
    }

    /// Listeners currently installed on `target`, in registration order.
    pub fn on(&self, target: K) -> &[ListenerSlot<C>] {
        self.nodes.get(&target).map_or(&[], Vec::as_slice)
    }

    /// Whether `target` holds a matching listener.
    pub fn has_listener(&self, target: K, event_type: &str, capture: Option<bool>, active_only: bool) -> bool {
        self.on(target).iter().any(|slot| {
            slot.hears(event_type)
                && (!active_only || !slot.options.passive)
                && capture.is_none_or(|want| want == slot.options.capture)
        })
    }

    /// Whether any target in this table holds a listener for `event_type`.
    pub fn has_any_for_type(&self, event_type: &str) -> bool {
        self.nodes
            .values()
            .any(|slots| slots.iter().any(|slot| slot.hears(event_type)))
    }

    /// Verify `id` is still installed on `target`; if `once` is set, remove it
    /// before returning `true`.
    pub fn take_if_live(&mut self, target: K, id: ListenerId, once: bool) -> bool {
        let Some(slots) = self.nodes.get_mut(&target) else {
            return false;
        };
        let Some(index) = slots.iter().position(|slot| slot.id == id) else {
            return false;
        };
        if once {
            slots.remove(index);
            if slots.is_empty() {
                self.nodes.remove(&target);
            }
        }
        true
    }

    /// Total number of registered listener slots across all targets.
    pub fn len(&self) -> usize {
        self.nodes.values().map(Vec::len).sum()
    }

    /// Whether no listener slots are registered.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Run DOM capture, target, and bubble propagation over `ancestors` and `target`.
///
/// `ancestors` is ordered from `target`'s direct parent to the outermost root.
/// `deliver` is called with `(node, phase, capture, outcome)` for:
/// 1. Each ancestor in reverse order (`DispatchPhase::Capture`, `capture = true`).
/// 2. `target` with `DispatchPhase::Target`, `capture = true`, then (unless
///    `immediate_propagation_stopped`) `DispatchPhase::Target`, `capture = false`.
/// 3. If `bubbles` and not `propagation_stopped`, each ancestor in forward order
///    (`DispatchPhase::Bubble`, `capture = false`).
pub fn propagate<N: Copy>(
    ancestors: &[N],
    target: N,
    bubbles: bool,
    mut deliver: impl FnMut(N, DispatchPhase, bool, &mut PropagationOutcome),
) -> PropagationOutcome {
    let mut outcome = PropagationOutcome::default();

    for &ancestor in ancestors.iter().rev() {
        deliver(ancestor, DispatchPhase::Capture, true, &mut outcome);
        if outcome.propagation_stopped {
            return outcome;
        }
    }

    deliver(target, DispatchPhase::Target, true, &mut outcome);
    if outcome.immediate_propagation_stopped {
        return outcome;
    }

    deliver(target, DispatchPhase::Target, false, &mut outcome);
    if outcome.propagation_stopped || !bubbles {
        return outcome;
    }

    for &ancestor in ancestors {
        deliver(ancestor, DispatchPhase::Bubble, false, &mut outcome);
        if outcome.propagation_stopped {
            break;
        }
    }

    outcome
}

#[cfg(feature = "ecs")]
mod ecs_listeners {
    use alloc::string::String;
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use core::any::Any;

    use acacia_core::Entity;
    use acacia_ecs::{Parent, Resource, World};

    use super::{
        DispatchPhase, ListenerId, ListenerOptions, ListenerSlot, ListenerSlots, PropagationOutcome, propagate,
    };

    /// Collect `target`'s ancestors along [`Parent`] from direct parent to root.
    pub fn ancestor_chain(world: &World, target: Entity) -> Vec<Entity> {
        let mut ancestors = Vec::new();
        let mut current = target;
        while let Some(parent) = world.get::<Parent>(current) {
            let parent_entity = parent.0;
            if !world.is_alive(parent_entity) || parent_entity == target || ancestors.contains(&parent_entity) {
                break;
            }
            ancestors.push(parent_entity);
            current = parent_entity;
        }
        ancestors
    }

    /// Context delivered to an [`EntityEventCallback`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct EntityEventContext {
        pub target: Entity,
        pub current_target: Entity,
        pub phase: DispatchPhase,
        pub options: ListenerOptions,
    }

    /// Callback owned by an entity-keyed listener slot in [`EventListeners`].
    pub trait EntityEventCallback: Send + Sync {
        /// Invoke this listener for a delivery, with no [`EventListeners`]
        /// borrow held.
        fn call(
            &self,
            world: &mut World,
            event: &dyn Any,
            context: EntityEventContext,
            outcome: &mut PropagationOutcome,
        );

        /// Optional downcast handle for owner-scoped listener cleanup.
        fn as_any(&self) -> Option<&dyn Any> {
            None
        }
    }

    /// World resource holding DOM-style event listener slots keyed by [`Entity`].
    #[derive(Default)]
    pub struct EventListeners {
        slots: ListenerSlots<Entity, Arc<dyn EntityEventCallback>>,
        cleanup_installed: bool,
    }

    impl Resource for EventListeners {}

    impl EventListeners {
        /// Empty entity listener store.
        pub fn new() -> Self {
            Self::default()
        }

        /// Borrow [`EventListeners`] mutably, inserting a default store and
        /// registering its despawn cleanup observer on first use.
        pub fn ensure_mut(world: &mut World) -> acacia_ecs::MutRef<'_, Self> {
            install_entity_listener_cleanup(world);
            world.resource_mut::<Self>()
        }

        /// Register a listener on `entity` for `event_type`.
        pub fn add(
            &mut self,
            entity: Entity,
            event_type: impl Into<String>,
            options: ListenerOptions,
            owner: u64,
            callback: Arc<dyn EntityEventCallback>,
        ) -> ListenerId {
            self.slots.add(entity, event_type, options, owner, callback)
        }

        /// Remove `id` from `entity`.
        pub fn remove(&mut self, entity: Entity, id: ListenerId) -> bool {
            self.slots.remove(entity, id)
        }

        /// Drop all listener slots attached to `entity`.
        pub fn remove_entity(&mut self, entity: Entity) -> bool {
            self.slots.remove_target(entity)
        }

        /// Drop all listener slots owned by `owner`.
        pub fn remove_owner(&mut self, owner: u64) {
            self.slots.remove_owner(owner);
        }

        /// Drop every listener slot satisfying `predicate`.
        pub fn remove_where(&mut self, predicate: impl FnMut(&ListenerSlot<Arc<dyn EntityEventCallback>>) -> bool) {
            self.slots.remove_where(predicate);
        }

        /// Listeners currently installed on `entity`.
        pub fn on(&self, entity: Entity) -> &[ListenerSlot<Arc<dyn EntityEventCallback>>] {
            self.slots.on(entity)
        }

        /// Whether `entity` holds any registered listener.
        pub fn has_any_on(&self, entity: Entity) -> bool {
            !self.slots.on(entity).is_empty()
        }

        /// Whether `entity` currently holds a slot with `id`.
        pub fn contains(&self, entity: Entity, id: ListenerId) -> bool {
            self.slots.on(entity).iter().any(|slot| slot.id == id)
        }

        /// Whether `entity` has a matching listener.
        pub fn has_listener(&self, entity: Entity, event_type: &str, capture: Option<bool>, active_only: bool) -> bool {
            self.slots.has_listener(entity, event_type, capture, active_only)
        }

        /// Whether any entity holds a listener for `event_type`.
        pub fn has_any_for_type(&self, event_type: &str) -> bool {
            self.slots.has_any_for_type(event_type)
        }

        /// Total number of registered slots across all entities.
        pub fn len(&self) -> usize {
            self.slots.len()
        }

        /// Whether no slots are registered.
        pub fn is_empty(&self) -> bool {
            self.slots.is_empty()
        }
    }

    /// Ensure [`EventListeners`] exists on `world` and that despawning an entity
    /// automatically drops its listener slots.
    pub fn install_entity_listener_cleanup(world: &mut World) {
        if world.get_resource::<EventListeners>().is_none() {
            world.insert_resource(EventListeners::new());
        }
        let already_installed = world.resource::<EventListeners>().cleanup_installed;
        if already_installed {
            return;
        }
        world.resource_mut::<EventListeners>().cleanup_installed = true;
        world.register_despawn_observer(|world, entity| {
            if let Some(mut listeners) = world.get_resource_mut::<EventListeners>() {
                listeners.remove_entity(entity);
            }
        });
    }

    /// Dispatch `event` for `event_type` along `target`'s [`Parent`] chain
    /// through [`EventListeners`].
    ///
    /// Listeners on each node are snapshotted when propagation reaches that node
    /// and invoked with no [`EventListeners`] borrow held, so callbacks may
    /// freely add/remove listeners or despawn entities. A `once` listener is
    /// removed before its callback runs.
    pub fn dispatch_on_parent_chain(
        world: &mut World,
        target: Entity,
        event_type: &str,
        bubbles: bool,
        event: &dyn Any,
    ) -> PropagationOutcome {
        if !world.is_alive(target) {
            return PropagationOutcome::default();
        }
        let has_any = world
            .get_resource::<EventListeners>()
            .is_some_and(|listeners| listeners.has_any_for_type(event_type));
        if !has_any {
            return PropagationOutcome::default();
        }
        let ancestors = ancestor_chain(world, target);
        propagate(&ancestors, target, bubbles, |node, phase, capture, outcome| {
            let matching: Vec<(ListenerId, ListenerOptions, Arc<dyn EntityEventCallback>)> = {
                let Some(listeners) = world.get_resource::<EventListeners>() else {
                    return;
                };
                listeners
                    .on(node)
                    .iter()
                    .filter(|slot| slot.hears(event_type) && slot.options.capture == capture)
                    .map(|slot| (slot.id, slot.options, Arc::clone(&slot.callback)))
                    .collect()
            };
            for (id, options, callback) in matching {
                if outcome.immediate_propagation_stopped {
                    break;
                }
                if !world.is_alive(node) {
                    return;
                }
                let live = world
                    .get_resource_mut::<EventListeners>()
                    .is_some_and(|mut listeners| listeners.slots.take_if_live(node, id, options.once));
                if !live {
                    continue;
                }
                callback.call(
                    world,
                    event,
                    EntityEventContext {
                        target,
                        current_target: node,
                        phase,
                        options,
                    },
                    outcome,
                );
            }
        })
    }
}

#[cfg(feature = "ecs")]
pub use ecs_listeners::{
    EntityEventCallback, EntityEventContext, EventListeners, ancestor_chain, dispatch_on_parent_chain,
    install_entity_listener_cleanup,
};
