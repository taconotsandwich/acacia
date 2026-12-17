//! Listener slots on their nodes, and dispatch to their callbacks between
//! routing steps, outside document and stream borrows.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::{Entity, World};
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    AbiType, UIActionEvent, UICommandError, UIDispatchOutcome, UIDispatchPhase, UIElementId, UIEventId, UIEventKey,
    UIEventPhase, UIEventSet, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerId, UIListenerOptions,
};

use super::{BorrowedSource, UIAction, UIActionSource, action_for_source, deliver_source_to_queue};
use crate::{MountedUIInstance, UIDocumentStore};

/// One listener on its node: the id it answers to, the event it hears, and
/// the callable it owns. Dropping the last slot clone releases the callable.
#[derive(Clone)]
pub(crate) struct ListenerSlot {
    pub(crate) id: UIListenerId,
    pub(crate) event: UIEventId,
    pub(crate) phase: UIEventPhase,
    pub(crate) options: UIListenerOptions,
    pub(crate) callback: Arc<dyn UIListenerCallback>,
}

impl ListenerSlot {
    fn hears(&self, key: UIEventKey) -> bool {
        self.event == key.id && self.phase == key.phase
    }

    fn owned_by(&self, owner: UIListenerHostKind, instance: Option<u64>) -> bool {
        self.callback.owner() == owner
            && instance.is_none_or(|instance| self.callback.owner_instance() == Some(instance))
    }
}

/// The next listener id. Ids are never reused, so an id a caller kept never
/// names a later listener; zero names none.
static NEXT_LISTENER: AtomicU64 = AtomicU64::new(1);

fn mint() -> UIListenerId {
    let raw = NEXT_LISTENER.fetch_add(1, Ordering::Relaxed);
    UIListenerId::abi_read(&raw.to_le_bytes()).expect("u64 decodes as UIListenerId")
}

/// The listener slots of one mounted instance, keyed by the element they
/// were registered on.
#[derive(Default)]
pub(crate) struct ListenerTable {
    nodes: BTreeMap<(u64, u32), Vec<ListenerSlot>>,
    events: UIEventSet,
}

fn slot(element: UIElementId) -> (u64, u32) {
    (element.slot, element.generation)
}

impl ListenerTable {
    pub(crate) fn on(&self, element: UIElementId) -> &[ListenerSlot] {
        self.nodes.get(&slot(element)).map_or(&[], Vec::as_slice)
    }

    fn remove(&mut self, element: UIElementId, listener: UIListenerId) -> bool {
        let Some(slots) = self.nodes.get_mut(&slot(element)) else {
            return false;
        };
        let Some(index) = slots.iter().position(|entry| entry.id == listener) else {
            return false;
        };
        slots.remove(index);
        if slots.is_empty() {
            self.nodes.remove(&slot(element));
        }
        self.refresh_events();
        true
    }

    /// Drop every slot on `element`, which is leaving the tree.
    pub(crate) fn remove_element(&mut self, element: UIElementId) {
        if self.nodes.remove(&slot(element)).is_some() {
            self.refresh_events();
        }
    }

    fn remove_owned_by(&mut self, owner: UIListenerHostKind, instance: Option<u64>) {
        self.nodes.retain(|_, slots| {
            slots.retain(|entry| !entry.owned_by(owner, instance));
            !slots.is_empty()
        });
        self.refresh_events();
    }

    fn refresh_events(&mut self) {
        self.events = self.nodes.values().flatten().fold(UIEventSet::EMPTY, |events, entry| {
            events | UIEventSet::of(entry.event, entry.phase)
        });
    }
}

impl MountedUIInstance {
    /// Install `callback` for `event` at `phase` on a live element and
    /// return the id of its slot. The slot owns the callback from here; a
    /// refused listener drops it.
    pub fn add_event_listener(
        &mut self,
        element: UIElementId,
        event: UIEventId,
        phase: UIEventPhase,
        options: UIListenerOptions,
        callback: Arc<dyn UIListenerCallback>,
    ) -> Result<UIListenerId, UICommandError> {
        self.resolve(element)?;
        if event.payload_kind(phase).is_none() {
            return Err(UICommandError::TransactionRejected);
        }
        let id = mint();
        self.code_listeners
            .nodes
            .entry(slot(element))
            .or_default()
            .push(ListenerSlot {
                id,
                event,
                phase,
                options,
                callback,
            });
        self.code_listeners.events |= UIEventSet::of(event, phase);
        Ok(id)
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

    pub(super) fn has_code_listener(&self, source: &UIActionSource, key: UIEventKey, active_only: bool) -> bool {
        let matches = |element, capture: Option<bool>| {
            self.code_listeners.on(element).iter().any(|entry| {
                entry.hears(key)
                    && (!active_only || !entry.options.passive.get())
                    && capture.is_none_or(|capture| capture == entry.options.capture.get())
            })
        };
        for ancestor in source.listeners.iter().rev() {
            if matches(ancestor.source.element, Some(true)) {
                return true;
            }
            if ancestor.capture_stop.contains(key.id, key.phase) {
                return false;
            }
        }
        if matches(source.element, None) {
            return true;
        }
        if !key.id.bubbles(key.phase) || source.stop.contains(key.id, key.phase) {
            return false;
        }
        for ancestor in &source.listeners {
            if matches(ancestor.source.element, Some(false)) {
                return true;
            }
            if ancestor.source.stop.contains(key.id, key.phase) {
                break;
            }
        }
        false
    }

    pub(super) fn needs_code_path(&self, key: UIEventKey) -> bool {
        self.code_listeners.events.contains(key.id, key.phase)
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
        source.listeners = UIActionSource::path(state, node, true).listeners;
    }
    let mut outcome = UIDispatchOutcome::default();
    let key = action.key;
    for ancestor in source.listeners.iter().rev() {
        let Some(listeners) = live_listeners(
            world,
            action,
            &ancestor.source,
            true,
            ancestor.hears_capture.contains(key.id, key.phase),
        ) else {
            return outcome;
        };
        deliver(
            world,
            action,
            &ancestor.source,
            UIDispatchPhase::Capture,
            arena,
            listeners,
            &mut outcome,
        );
        if outcome.propagation_stopped || ancestor.capture_stop.contains(key.id, key.phase) {
            return outcome;
        }
    }
    if let Some(store) = world.get_resource::<UIDocumentStore>()
        && let Some(state) = store.get(action.canvas)
    {
        state.note_cue_target(source.element, key);
    }
    if let Some(listeners) = live_listeners(world, action, source, true, false) {
        deliver(
            world,
            action,
            source,
            UIDispatchPhase::Target,
            arena,
            listeners,
            &mut outcome,
        );
    }
    if outcome.immediate_propagation_stopped {
        return outcome;
    }
    if let Some(listeners) = live_listeners(world, action, source, false, true) {
        deliver(
            world,
            action,
            source,
            UIDispatchPhase::Target,
            arena,
            listeners,
            &mut outcome,
        );
    }
    if outcome.propagation_stopped || !key.id.bubbles(key.phase) || source.stop.contains(key.id, key.phase) {
        return outcome;
    }
    for ancestor in &source.listeners {
        let Some(listeners) = live_listeners(
            world,
            action,
            &ancestor.source,
            false,
            ancestor.hears.contains(key.id, key.phase),
        ) else {
            break;
        };
        deliver(
            world,
            action,
            &ancestor.source,
            UIDispatchPhase::Bubble,
            arena,
            listeners,
            &mut outcome,
        );
        if outcome.propagation_stopped || ancestor.source.stop.contains(key.id, key.phase) {
            break;
        }
    }
    outcome
}

struct Delivery {
    record: bool,
    code: Vec<ListenerSlot>,
}

fn live_listeners(
    world: &World,
    action: &UIAction,
    source: &UIActionSource,
    capture: bool,
    record: bool,
) -> Option<Delivery> {
    let store = world.get_resource::<UIDocumentStore>()?;
    let state = store.get(action.canvas)?;
    let code = state
        .code_listeners
        .on(source.element)
        .iter()
        .filter(|entry| entry.hears(action.key) && entry.options.capture.get() == capture)
        .cloned()
        .collect();
    Some(Delivery { record, code })
}

fn deliver(
    world: &mut World,
    action: &UIAction,
    source: &UIActionSource,
    phase: UIDispatchPhase,
    arena: &[u8],
    delivery: Delivery,
    outcome: &mut UIDispatchOutcome,
) {
    if delivery.record
        && let Some(queue) = world.get_resource_mut::<EngineEventQueue>()
    {
        deliver_source_to_queue(queue, &mut Vec::new(), source, action, phase, arena);
    }
    let Some(frame) = world.get_resource::<EngineEventQueue>().map(|queue| queue.frame()) else {
        return;
    };
    if delivery.code.is_empty() {
        return;
    }
    let Some((event, arena)) =
        action_for_source(frame, 0, BorrowedSource::from(source), action, phase, arena, Vec::new())
    else {
        return;
    };
    dispatch_calls(world, action, source.element, delivery.code, event, &arena, outcome);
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
    listeners: Vec<ListenerSlot>,
    event: UIActionEvent,
    arena: &[u8],
    outcome: &mut UIDispatchOutcome,
) {
    for listener in listeners {
        if outcome.immediate_propagation_stopped {
            break;
        }
        {
            let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
                return;
            };
            let Some(state) = store.get_mut(action.canvas) else {
                return;
            };
            if state.resolve(element).is_err() {
                return;
            }
            if !state
                .code_listeners
                .on(element)
                .iter()
                .any(|entry| entry.id == listener.id)
            {
                continue;
            }
            if listener.options.once.get() {
                state.code_listeners.remove(element, listener.id);
            }
        }
        listener.callback.call(
            world,
            UIListenerCall {
                options: listener.options,
                action: event,
                arena,
            },
            outcome,
        );
    }
}
