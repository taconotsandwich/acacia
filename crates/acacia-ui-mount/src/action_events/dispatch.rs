//! UI event listener registration and DOM propagation backed directly by
//! `acacia_events::EventListeners` and `acacia_events::dispatch_on_parent_chain`.

use std::any::Any;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::{Entity, World};
use acacia_events::{
    DispatchPhase, EngineEventQueue, EntityEventCallback, EntityEventContext, EventListeners, ListenerId,
    ListenerOptions, PropagationOutcome, ancestor_chain, dispatch_on_parent_chain, propagate,
};
use acacia_ui_api::{
    AbiType, UIBool, UICommandError, UIDispatchOutcome, UIDispatchPhase, UIEventKey, UIListenerCall,
    UIListenerCallback, UIListenerHostKind, UIListenerId, UIListenerOptions, dom_event_name,
};

use super::{BorrowedSource, DeliveryTarget, UIAction, UIActionSource, action_for_delivery};
use crate::{MountedUIInstance, UIDocumentStore};

fn to_listener_id(id: UIListenerId) -> Option<ListenerId> {
    ListenerId::from_raw(id.value())
}

fn to_ui_listener_id(id: ListenerId) -> UIListenerId {
    UIListenerId::abi_read(&id.value().to_le_bytes()).expect("u64 decodes as UIListenerId")
}

fn to_event_options(options: UIListenerOptions) -> ListenerOptions {
    ListenerOptions {
        capture: options.capture.get(),
        passive: options.passive.get(),
        once: options.once.get(),
    }
}

fn to_ui_options(options: ListenerOptions) -> UIListenerOptions {
    UIListenerOptions {
        capture: UIBool::new(options.capture),
        passive: UIBool::new(options.passive),
        once: UIBool::new(options.once),
    }
}

const fn to_ui_dispatch_phase(phase: DispatchPhase) -> UIDispatchPhase {
    match phase {
        DispatchPhase::Capture => UIDispatchPhase::Capture,
        DispatchPhase::Target => UIDispatchPhase::Target,
        DispatchPhase::Bubble => UIDispatchPhase::Bubble,
    }
}

/// Payload carried through [`dispatch_on_parent_chain`] for UI events.
enum UIDispatchPayload {
    Queued {
        action: UIAction,
        target_source: UIActionSource,
        arena: Vec<u8>,
        frame: u64,
    },
    Synthetic {
        canvas: Entity,
        target: Entity,
        window: u64,
        authored_id: String,
        event: acacia_ui_api::UIEvent,
    },
}

/// Adapter storing a [`UIListenerCallback`] inside [`EventListeners`].
struct UIEntityListenerCallback {
    canvas: Entity,
    inner: Arc<dyn UIListenerCallback>,
}

impl EntityEventCallback for UIEntityListenerCallback {
    fn call(&self, world: &mut World, event: &dyn Any, context: EntityEventContext, outcome: &mut PropagationOutcome) {
        let Some(payload) = event.downcast_ref::<UIDispatchPayload>() else {
            return;
        };
        match payload {
            UIDispatchPayload::Queued {
                action,
                target_source,
                arena,
                frame,
            } => {
                if self.canvas != action.canvas {
                    return;
                }
                let Some((record, arena)) = action_for_delivery(
                    DeliveryTarget {
                        frame: *frame,
                        sequence: 0,
                        current_target: context.current_target,
                        target: BorrowedSource::from(target_source),
                        dispatch_phase: to_ui_dispatch_phase(context.phase),
                    },
                    action,
                    arena,
                    Vec::new(),
                ) else {
                    return;
                };
                let mut ui_outcome = UIDispatchOutcome {
                    default_prevented: outcome.default_prevented,
                    propagation_stopped: outcome.propagation_stopped,
                    immediate_propagation_stopped: outcome.immediate_propagation_stopped,
                };
                self.inner.call(
                    world,
                    UIListenerCall {
                        canvas: action.canvas,
                        options: to_ui_options(context.options),
                        action: record,
                        arena: &arena,
                        synthetic: None,
                    },
                    &mut ui_outcome,
                );
                outcome.default_prevented = ui_outcome.default_prevented;
                outcome.propagation_stopped = ui_outcome.propagation_stopped;
                outcome.immediate_propagation_stopped = ui_outcome.immediate_propagation_stopped;
            }
            UIDispatchPayload::Synthetic {
                canvas,
                target,
                window,
                authored_id,
                event,
            } => {
                if self.canvas != *canvas {
                    return;
                }
                let mut prepared = event.clone();
                let mut ui_outcome = UIDispatchOutcome {
                    default_prevented: outcome.default_prevented,
                    propagation_stopped: outcome.propagation_stopped,
                    immediate_propagation_stopped: outcome.immediate_propagation_stopped,
                };
                acacia_ui_api::engine::prepare_synthetic_event(
                    &mut prepared,
                    *canvas,
                    *target,
                    context.current_target,
                    *window,
                    authored_id.clone(),
                    to_ui_dispatch_phase(context.phase),
                    context.options.passive,
                    acacia_events::PropagationOutcome {
                        default_prevented: ui_outcome.default_prevented,
                        propagation_stopped: ui_outcome.propagation_stopped,
                        immediate_propagation_stopped: ui_outcome.immediate_propagation_stopped,
                    },
                );
                let dummy = acacia_ui_api::UIEventRecord::new(
                    0,
                    0,
                    0,
                    acacia_events::entity_to_u64(context.current_target),
                    acacia_ui_api::UIEventId::Reset.at(acacia_ui_api::UIEventPhase::End),
                    acacia_ui_api::UIActionModifiers::EMPTY,
                    acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::None),
                )
                .expect("reset-end record is valid");
                self.inner.call(
                    world,
                    UIListenerCall {
                        canvas: *canvas,
                        options: to_ui_options(context.options),
                        action: dummy,
                        arena: &[],
                        synthetic: Some(&prepared),
                    },
                    &mut ui_outcome,
                );
                outcome.default_prevented = ui_outcome.default_prevented;
                outcome.propagation_stopped = ui_outcome.propagation_stopped;
                outcome.immediate_propagation_stopped = ui_outcome.immediate_propagation_stopped;
            }
        }
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

/// Dispatch a synthetic DOM event synchronously along `target`'s `Parent` chain.
pub(crate) fn dispatch_synthetic(
    world: &mut World,
    canvas: Entity,
    target: Entity,
    window: u64,
    authored_id: String,
    event: &mut acacia_ui_api::UIEvent,
) -> UIDispatchOutcome {
    let payload = UIDispatchPayload::Synthetic {
        canvas,
        target,
        window,
        authored_id,
        event: event.clone(),
    };
    let prop = dispatch_on_parent_chain(world, target, event.event_type(), event.bubbles(), &payload);
    if prop.default_prevented {
        event.prevent_default();
    }
    if prop.propagation_stopped {
        event.stop_propagation();
    }
    if prop.immediate_propagation_stopped {
        event.stop_immediate_propagation();
    }
    UIDispatchOutcome {
        default_prevented: prop.default_prevented,
        propagation_stopped: prop.propagation_stopped,
        immediate_propagation_stopped: prop.immediate_propagation_stopped,
    }
}

/// Remove `listener` from `entity` in `world`'s [`EventListeners`].
pub(crate) fn remove_entity_listener(world: &mut World, entity: Entity, listener: UIListenerId) -> bool {
    let Some(id) = to_listener_id(listener) else {
        return false;
    };
    world
        .get_resource_mut::<EventListeners>()
        .is_some_and(|listeners| listeners.remove(entity, id))
}

/// Whether `entity` holds `listener` in `world`'s [`EventListeners`].
pub(crate) fn has_entity_listener(world: &World, entity: Entity, listener: UIListenerId) -> bool {
    let Some(id) = to_listener_id(listener) else {
        return false;
    };
    world
        .get_resource::<EventListeners>()
        .is_some_and(|listeners| listeners.contains(entity, id))
}

/// Whether `entity` holds any listener slot in `world`'s [`EventListeners`].
pub(crate) fn has_any_entity_listener(world: &World, entity: Entity) -> bool {
    world
        .get_resource::<EventListeners>()
        .is_some_and(|listeners| listeners.has_any_on(entity))
}

/// Remove every UI listener owned by `owner` (or only `instance`) from
/// `world`'s [`EventListeners`].
pub(crate) fn remove_listeners_of(world: &mut World, owner: UIListenerHostKind, instance: Option<u64>) {
    let Some(listeners) = world.get_resource_mut::<EventListeners>() else {
        return;
    };
    listeners.remove_where(|slot| {
        let Some(ui_cb) = slot
            .callback
            .as_any()
            .and_then(|any| any.downcast_ref::<UIEntityListenerCallback>())
        else {
            return false;
        };
        ui_cb.inner.owner() == owner && instance.is_none_or(|wanted| ui_cb.inner.owner_instance() == Some(wanted))
    });
}

impl MountedUIInstance {
    /// Install `callback` for DOM `event_type` on a live element in `world`'s
    /// [`EventListeners`] and return its slot id.
    pub fn add_event_listener(
        &mut self,
        world: &mut World,
        element: Entity,
        event_type: &str,
        options: UIListenerOptions,
        callback: Arc<dyn UIListenerCallback>,
    ) -> Result<UIListenerId, UICommandError> {
        let entity = self.resolve(world, element)?;
        if event_type.is_empty() {
            return Err(UICommandError::TransactionRejected);
        }
        let wrapped: Arc<dyn EntityEventCallback> = Arc::new(UIEntityListenerCallback {
            canvas: self.canvas,
            inner: callback,
        });
        let id = EventListeners::ensure_mut(world).add(entity, event_type, to_event_options(options), 0, wrapped);
        Ok(to_ui_listener_id(id))
    }

    /// Install `callback` for DOM `event_type` on a live element using shared
    /// [`World`] access when [`EventListeners`] is already installed.
    pub fn add_event_listener_in_world(
        &self,
        world: &World,
        element: Entity,
        event_type: &str,
        options: UIListenerOptions,
        callback: Arc<dyn UIListenerCallback>,
    ) -> Result<UIListenerId, UICommandError> {
        let entity = self.resolve(world, element)?;
        if event_type.is_empty() {
            return Err(UICommandError::TransactionRejected);
        }
        let Some(mut listeners) = world.resources().borrow_mut::<EventListeners>() else {
            return Err(UICommandError::TransactionRejected);
        };
        let wrapped: Arc<dyn EntityEventCallback> = Arc::new(UIEntityListenerCallback {
            canvas: self.canvas,
            inner: callback,
        });
        let id = listeners.add(entity, event_type, to_event_options(options), 0, wrapped);
        Ok(to_ui_listener_id(id))
    }

    /// Remove `listener` from `element` in `world`'s [`EventListeners`].
    pub fn remove_event_listener(&mut self, world: &mut World, element: Entity, listener: UIListenerId) -> bool {
        let Ok(entity) = self.resolve(world, element) else {
            return false;
        };
        remove_entity_listener(world, entity, listener)
    }

    /// Remove `listener` from `element` using shared [`World`] access.
    pub fn remove_event_listener_in_world(&self, world: &World, element: Entity, listener: UIListenerId) -> bool {
        let Ok(entity) = self.resolve(world, element) else {
            return false;
        };
        remove_reserved_event_listener_in_world(world, entity, listener)
    }
}

pub(crate) fn add_reserved_event_listener_in_world(
    world: &World,
    canvas: Entity,
    entity: Entity,
    event_type: &str,
    options: UIListenerOptions,
    callback: Arc<dyn UIListenerCallback>,
) -> Result<UIListenerId, UICommandError> {
    if event_type.is_empty() {
        return Err(UICommandError::TransactionRejected);
    }
    let Some(mut listeners) = world.resources().borrow_mut::<EventListeners>() else {
        return Err(UICommandError::TransactionRejected);
    };
    let wrapped: Arc<dyn EntityEventCallback> = Arc::new(UIEntityListenerCallback {
        canvas,
        inner: callback,
    });
    let id = listeners.add(entity, event_type, to_event_options(options), 0, wrapped);
    Ok(to_ui_listener_id(id))
}

pub(crate) fn remove_reserved_event_listener_in_world(world: &World, entity: Entity, listener: UIListenerId) -> bool {
    let Some(id) = to_listener_id(listener) else {
        return false;
    };
    world
        .resources()
        .borrow_mut::<EventListeners>()
        .is_some_and(|mut listeners| listeners.remove(entity, id))
}

impl MountedUIInstance {
    pub(crate) fn has_code_listener(
        &self,
        world: &World,
        source: &UIActionSource,
        key: UIEventKey,
        active_only: bool,
    ) -> bool {
        let Some(event_type) = dom_event_name(key.id, key.phase) else {
            return false;
        };
        let Some(listeners) = world.get_resource::<EventListeners>() else {
            return false;
        };
        if !listeners.has_any_for_type(event_type) {
            return false;
        }
        if world.is_alive(source.node) {
            return has_entity_path_listener(world, &listeners, source.node, event_type, key, active_only);
        }
        let bubbles = key.id.bubbles(key.phase);
        for &ancestor in source.ancestors.iter().rev() {
            if world.is_alive(ancestor) && listeners.has_listener(ancestor, event_type, Some(true), active_only) {
                return true;
            }
        }
        if !bubbles {
            return false;
        }
        for &ancestor in &source.ancestors {
            if world.is_alive(ancestor) && listeners.has_listener(ancestor, event_type, Some(false), active_only) {
                return true;
            }
        }
        false
    }

    pub(crate) fn has_code_listener_on_node(
        &self,
        world: &World,
        node: Entity,
        key: UIEventKey,
        active_only: bool,
    ) -> bool {
        let Some(event_type) = dom_event_name(key.id, key.phase) else {
            return false;
        };
        let Some(listeners) = world.get_resource::<EventListeners>() else {
            return false;
        };
        if !listeners.has_any_for_type(event_type) {
            return false;
        }
        has_entity_path_listener(world, &listeners, node, event_type, key, active_only)
    }
}

fn has_entity_path_listener(
    world: &World,
    listeners: &EventListeners,
    node: Entity,
    event_type: &str,
    key: UIEventKey,
    active_only: bool,
) -> bool {
    if listeners.has_listener(node, event_type, None, active_only) {
        return true;
    }
    let bubbles = key.id.bubbles(key.phase);
    let capture = if bubbles { None } else { Some(true) };
    for ancestor in ancestor_chain(world, node) {
        if listeners.has_listener(ancestor, event_type, capture, active_only) {
            return true;
        }
    }
    false
}

pub(super) struct PendingEvent {
    pub(super) action: UIAction,
    pub(super) source: UIActionSource,
    pub(super) arena: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct DispatchQueue {
    pending: Mutex<VecDeque<(u64, PendingEvent)>>,
    next: AtomicU64,
    dispatching: AtomicBool,
}

impl DispatchQueue {
    pub(super) fn push(&self, event: PendingEvent) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.pending.lock().expect("UI dispatch queue").push_back((id, event));
        id
    }

    pub(super) fn dispatching(&self) -> bool {
        self.dispatching.load(Ordering::Relaxed)
    }
}

struct Dispatching<'a>(&'a AtomicBool);

impl Drop for Dispatching<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Dispatch the next queued event while no UI resources are borrowed.
pub fn dispatch_next(world: &mut World) -> Option<(Entity, u64, UIDispatchOutcome)> {
    let queue = world.get_resource::<UIDocumentStore>()?.dispatch_queue.clone();
    if queue.dispatching() {
        return None;
    }
    let (id, pending) = queue.pending.lock().expect("UI dispatch queue").pop_front()?;
    queue.dispatching.store(true, Ordering::Relaxed);
    let _scope = Dispatching(&queue.dispatching);
    Some((pending.action.canvas, id, dispatch(world, pending)))
}

fn dispatch(world: &mut World, mut pending: PendingEvent) -> UIDispatchOutcome {
    let Some(event_type) = dom_event_name(pending.action.key.id, pending.action.key.phase) else {
        return UIDispatchOutcome::default();
    };
    let Some(frame) = world.get_resource::<EngineEventQueue>().map(|queue| queue.frame()) else {
        return UIDispatchOutcome::default();
    };
    let target = pending.source.node;
    let bubbles = pending.action.key.id.bubbles(pending.action.key.phase);
    if world.is_alive(target) {
        if let Some(store) = world.get_resource::<UIDocumentStore>()
            && let Some(state) = store.get(pending.action.canvas)
        {
            pending.source.ancestors = UIActionSource::ancestors_of(world, state, target);
        }
        let payload = UIDispatchPayload::Queued {
            action: pending.action,
            target_source: pending.source,
            arena: pending.arena,
            frame,
        };
        let prop_outcome = dispatch_on_parent_chain(world, target, event_type, bubbles, &payload);
        return UIDispatchOutcome {
            default_prevented: prop_outcome.default_prevented,
            propagation_stopped: prop_outcome.propagation_stopped,
            immediate_propagation_stopped: prop_outcome.immediate_propagation_stopped,
        };
    }

    // Target was despawned after capture; still propagate across any captured
    // ancestors that remain alive.
    let captured_ancestors: Vec<Entity> = pending
        .source
        .ancestors
        .iter()
        .copied()
        .filter(|&entity| world.is_alive(entity))
        .collect();
    if captured_ancestors.is_empty() {
        return UIDispatchOutcome::default();
    }
    let payload = UIDispatchPayload::Queued {
        action: pending.action,
        target_source: pending.source,
        arena: pending.arena,
        frame,
    };
    let prop_outcome = propagate(&captured_ancestors, target, bubbles, |node, phase, capture, outcome| {
        if !world.is_alive(node) {
            return;
        }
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
            let live = world.get_resource_mut::<EventListeners>().is_some_and(|listeners| {
                let exists = listeners.contains(node, id);
                if exists && options.once {
                    listeners.remove(node, id);
                }
                exists
            });
            if !live {
                continue;
            }
            callback.call(
                world,
                &payload,
                EntityEventContext {
                    target,
                    current_target: node,
                    phase,
                    options,
                },
                outcome,
            );
        }
    });
    UIDispatchOutcome {
        default_prevented: prop_outcome.default_prevented,
        propagation_stopped: prop_outcome.propagation_stopped,
        immediate_propagation_stopped: prop_outcome.immediate_propagation_stopped,
    }
}
