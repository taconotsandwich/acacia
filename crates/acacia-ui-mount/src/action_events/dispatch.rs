//! Listener slots backed by `acacia-events::ListenerSlots`, and DOM
//! propagation routed through `acacia-events::propagate`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::{Entity, World};
use acacia_events::{
    DispatchPhase, EngineEventQueue, ListenerId, ListenerOptions, ListenerSlot, ListenerSlots, PropagationOutcome,
    propagate,
};
use acacia_ui_api::{
    AbiType, UIActionEvent, UIBool, UICommandError, UIDispatchOutcome, UIDispatchPhase, UIElementId, UIEventId,
    UIEventKey, UIEventPhase, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerId, UIListenerOptions,
    dom_event_name, is_dom_event_name,
};

use super::{BorrowedSource, DeliveryTarget, UIAction, UIActionSource, action_for_delivery};
use crate::{MountedUIInstance, UIDocumentStore};

type SlotKey = (u64, u32);
type UIListenerSlot = ListenerSlot<Arc<dyn UIListenerCallback>>;

fn slot_key(element: UIElementId) -> SlotKey {
    (element.slot, element.generation)
}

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

/// The listener slots of one mounted instance, keyed by the element they
/// were registered on and stored in `acacia-events::ListenerSlots`.
#[derive(Default)]
pub(crate) struct ListenerTable {
    slots: ListenerSlots<SlotKey, Arc<dyn UIListenerCallback>>,
}

impl ListenerTable {
    pub(crate) fn has_any_on(&self, element: UIElementId) -> bool {
        !self.slots.on(slot_key(element)).is_empty()
    }

    pub(crate) fn contains(&self, element: UIElementId, listener: UIListenerId) -> bool {
        let Some(id) = to_listener_id(listener) else {
            return false;
        };
        self.slots.on(slot_key(element)).iter().any(|entry| entry.id == id)
    }

    fn add(
        &mut self,
        element: UIElementId,
        event_type: &str,
        options: UIListenerOptions,
        callback: Arc<dyn UIListenerCallback>,
    ) -> UIListenerId {
        let id = self
            .slots
            .add(slot_key(element), event_type, to_event_options(options), 0, callback);
        to_ui_listener_id(id)
    }

    fn remove(&mut self, element: UIElementId, listener: UIListenerId) -> bool {
        let Some(id) = to_listener_id(listener) else {
            return false;
        };
        self.slots.remove(slot_key(element), id)
    }

    /// Drop every slot on `element`, which is leaving the tree.
    pub(crate) fn remove_element(&mut self, element: UIElementId) {
        self.slots.remove_target(slot_key(element));
    }

    fn remove_owned_by(&mut self, owner: UIListenerHostKind, instance: Option<u64>) {
        self.slots.remove_where(|entry| {
            entry.callback.owner() == owner
                && instance.is_none_or(|instance| entry.callback.owner_instance() == Some(instance))
        });
    }

    fn has_any_for_type(&self, event_type: &str) -> bool {
        !self.slots.is_empty() && self.slots.has_any_for_type(event_type)
    }

    fn has_listener(&self, element: UIElementId, event_type: &str, capture: Option<bool>, active_only: bool) -> bool {
        self.slots
            .has_listener(slot_key(element), event_type, capture, active_only)
    }

    fn snapshot(&self, element: UIElementId, event_type: &str, capture: bool) -> Vec<UIListenerSlot> {
        self.slots
            .on(slot_key(element))
            .iter()
            .filter(|entry| entry.hears(event_type) && entry.options.capture == capture)
            .cloned()
            .collect()
    }

    fn take_if_live(&mut self, element: UIElementId, id: ListenerId, once: bool) -> bool {
        self.slots.take_if_live(slot_key(element), id, once)
    }
}

impl MountedUIInstance {
    /// Install `callback` for DOM `event_type` on a live element and return
    /// the id of its slot. The slot owns the callback from here; a refused
    /// listener drops it.
    pub fn add_event_listener_by_name(
        &mut self,
        element: UIElementId,
        event_type: &str,
        options: UIListenerOptions,
        callback: Arc<dyn UIListenerCallback>,
    ) -> Result<UIListenerId, UICommandError> {
        self.resolve(element)?;
        if !is_dom_event_name(event_type) {
            return Err(UICommandError::TransactionRejected);
        }
        Ok(self.code_listeners.add(element, event_type, options, callback))
    }

    /// Install `callback` for `(event, phase)` on a live element and return
    /// the id of its slot.
    pub fn add_event_listener(
        &mut self,
        element: UIElementId,
        event: UIEventId,
        phase: UIEventPhase,
        options: UIListenerOptions,
        callback: Arc<dyn UIListenerCallback>,
    ) -> Result<UIListenerId, UICommandError> {
        let event_type = dom_event_name(event, phase).ok_or(UICommandError::TransactionRejected)?;
        self.add_event_listener_by_name(element, event_type, options, callback)
    }

    /// Remove the listener `listener` from `element`, dropping its slot and
    /// with it the callable, once no call of it is in flight.
    pub fn remove_event_listener(&mut self, element: UIElementId, listener: UIListenerId) -> bool {
        self.code_listeners.remove(element, listener)
    }

    /// Remove every listener `owner` owns, or only those of its `instance`.
    pub(crate) fn remove_listeners_of(&mut self, owner: UIListenerHostKind, instance: Option<u64>) {
        self.code_listeners.remove_owned_by(owner, instance);
    }

    pub(crate) fn has_code_listener(&self, source: &UIActionSource, key: UIEventKey, active_only: bool) -> bool {
        let Some(event_type) = dom_event_name(key.id, key.phase) else {
            return false;
        };
        if !self.code_listeners.has_any_for_type(event_type) {
            return false;
        }
        for &ancestor in source.ancestors.iter().rev() {
            if self
                .code_listeners
                .has_listener(ancestor, event_type, Some(true), active_only)
            {
                return true;
            }
        }
        if self
            .code_listeners
            .has_listener(source.element, event_type, None, active_only)
        {
            return true;
        }
        if !key.id.bubbles(key.phase) {
            return false;
        }
        for &ancestor in &source.ancestors {
            if self
                .code_listeners
                .has_listener(ancestor, event_type, Some(false), active_only)
            {
                return true;
            }
        }
        false
    }

    pub(crate) fn has_code_listener_on_node(&self, node: u32, key: UIEventKey, active_only: bool) -> bool {
        let Some(event_type) = dom_event_name(key.id, key.phase) else {
            return false;
        };
        if !self.code_listeners.has_any_for_type(event_type) {
            return false;
        }
        let target = self.identify(node);
        if self.code_listeners.has_listener(target, event_type, None, active_only) {
            return true;
        }
        let bubbles = key.id.bubbles(key.phase);
        let view = self.view();
        let mut ancestor = view.live_node(node).and_then(|live| live.parent());
        while let Some(index) = ancestor {
            let Some(live) = view.live_node(index) else {
                break;
            };
            if !live.node().is_select_picker {
                let element = self.identify(index);
                let capture = if bubbles { None } else { Some(true) };
                if self
                    .code_listeners
                    .has_listener(element, event_type, capture, active_only)
                {
                    return true;
                }
            }
            ancestor = live.parent();
        }
        false
    }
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
    let PendingEvent { action, source, arena } = &mut pending;
    if let Some(store) = world.get_resource::<UIDocumentStore>()
        && let Some(state) = store.get(action.canvas)
        && let Ok(node) = state.resolve(source.element)
    {
        source.ancestors = UIActionSource::ancestors_of(state, node);
    }
    let Some(event_type) = dom_event_name(action.key.id, action.key.phase) else {
        return UIDispatchOutcome::default();
    };
    let ancestors = source.ancestors.clone();
    let target = source.element;
    let bubbles = action.key.id.bubbles(action.key.phase);
    let step_ctx = DispatchStep {
        action,
        target_source: source,
        event_type,
        arena,
    };
    let prop_outcome = propagate(
        &ancestors,
        target,
        bubbles,
        |current_element, phase, capture, outcome| {
            deliver(
                world,
                &step_ctx,
                current_element,
                to_ui_dispatch_phase(phase),
                capture,
                outcome,
            );
        },
    );
    UIDispatchOutcome {
        default_prevented: prop_outcome.default_prevented,
        propagation_stopped: prop_outcome.propagation_stopped,
        immediate_propagation_stopped: prop_outcome.immediate_propagation_stopped,
    }
}

struct DispatchStep<'a> {
    action: &'a UIAction,
    target_source: &'a UIActionSource,
    event_type: &'a str,
    arena: &'a [u8],
}

fn deliver(
    world: &mut World,
    step: &DispatchStep<'_>,
    current_element: UIElementId,
    phase: UIDispatchPhase,
    capture: bool,
    outcome: &mut PropagationOutcome,
) {
    let listeners = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        let Some(state) = store.get(step.action.canvas) else {
            return;
        };
        if state.resolve(current_element).is_err() {
            return;
        }
        state.code_listeners.snapshot(current_element, step.event_type, capture)
    };
    if listeners.is_empty() {
        return;
    }
    let Some(frame) = world.get_resource::<EngineEventQueue>().map(|queue| queue.frame()) else {
        return;
    };
    let Some((event, arena)) = action_for_delivery(
        DeliveryTarget {
            frame,
            sequence: 0,
            current_target: current_element,
            target: BorrowedSource::from(step.target_source),
            dispatch_phase: phase,
        },
        step.action,
        step.arena,
        Vec::new(),
    ) else {
        return;
    };
    dispatch_calls(world, step.action, current_element, listeners, event, &arena, outcome);
}

/// Call the listeners collected when dispatch reached `element`, in order.
///
/// Each is called only while its slot is still on the node, so a listener an
/// earlier one removed is skipped; a `once` slot is removed before its call.
/// The call holds its own clone of the callback and no store borrow, so a
/// listener may remove itself, its node or the whole document.
fn dispatch_calls(
    world: &mut World,
    action: &UIAction,
    element: UIElementId,
    listeners: Vec<UIListenerSlot>,
    event: UIActionEvent,
    arena: &[u8],
    outcome: &mut PropagationOutcome,
) {
    let mut ui_outcome = UIDispatchOutcome {
        default_prevented: outcome.default_prevented,
        propagation_stopped: outcome.propagation_stopped,
        immediate_propagation_stopped: outcome.immediate_propagation_stopped,
    };
    for listener in listeners {
        if ui_outcome.immediate_propagation_stopped {
            break;
        }
        {
            let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
                break;
            };
            let Some(state) = store.get_mut(action.canvas) else {
                break;
            };
            if state.resolve(element).is_err() {
                break;
            }
            if !state
                .code_listeners
                .take_if_live(element, listener.id, listener.options.once)
            {
                continue;
            }
        }
        listener.callback.call(
            world,
            UIListenerCall {
                options: to_ui_options(listener.options),
                action: event,
                arena,
            },
            &mut ui_outcome,
        );
    }
    outcome.default_prevented = ui_outcome.default_prevented;
    outcome.propagation_stopped = ui_outcome.propagation_stopped;
    outcome.immediate_propagation_stopped = ui_outcome.immediate_propagation_stopped;
}
