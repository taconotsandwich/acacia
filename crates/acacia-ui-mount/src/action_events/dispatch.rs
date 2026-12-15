//! Dispatch code listeners between routing steps, outside document and stream borrows.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_ecs::{Entity, World};
use acacia_events::EngineEventQueue;
use acacia_ffi_abi::HandleTable;
use acacia_ui_api::{
    AbiType, UiActionEvent, UiCommandError, UiCommandListener, UiCommandListenerId, UiDispatchOutcome, UiDispatchPhase,
    UiElementId, UiEventKey, UiEventSet, UiListenerCall, UiListenerHostKind, UiListenerHosts, UiListenerId,
};

use super::{BorrowedSource, UIAction, UIActionSource, action_for_source, deliver_source_to_queue};
use crate::{MountedUIInstance, UIDocumentStore};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ListenerSlot {
    pub(crate) canvas: Option<Entity>,
    pub(crate) element: UiElementId,
    pub(crate) host: UiListenerHostKind,
}

#[derive(Default)]
pub(crate) struct ListenerHandleTable {
    table: Mutex<HandleTable<ListenerSlot>>,
}

impl ListenerHandleTable {
    fn lock(&self) -> MutexGuard<'_, HandleTable<ListenerSlot>> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn insert(&self, slot: ListenerSlot) -> Option<UiListenerId> {
        self.lock()
            .insert(slot)
            .map(|raw| UiListenerId::abi_read(&raw.to_le_bytes()).expect("u64 decodes as UiListenerId"))
    }

    pub(crate) fn get(&self, listener: UiListenerId) -> Option<ListenerSlot> {
        self.lock().get(listener.value()).copied()
    }

    pub(crate) fn remove(&self, listener: UiListenerId) -> Option<ListenerSlot> {
        self.lock().remove(listener.value())
    }
}

#[derive(Default)]
pub(crate) struct ListenerTable {
    handles: Arc<ListenerHandleTable>,
    canvas: Option<Entity>,
    nodes: BTreeMap<(u64, u32), Vec<UiCommandListener>>,
    events: UiEventSet,
}

fn slot(element: UiElementId) -> (u64, u32) {
    (element.slot, element.generation)
}

impl ListenerTable {
    pub(crate) fn attach_handles(&mut self, handles: Arc<ListenerHandleTable>, canvas: Entity) {
        debug_assert!(
            self.nodes.is_empty(),
            "listeners must be registered after inserting the mounted instance into UIDocumentStore"
        );
        self.handles = handles;
        self.canvas = Some(canvas);
    }

    pub(crate) fn attach_handles_from(&mut self, previous: &Self) {
        debug_assert!(self.nodes.is_empty());
        self.handles = Arc::clone(&previous.handles);
        self.canvas = previous.canvas;
    }

    pub(crate) fn on(&self, element: UiElementId) -> &[UiCommandListener] {
        self.nodes.get(&slot(element)).map_or(&[], Vec::as_slice)
    }

    fn mint(&self, element: UiElementId, host: UiListenerHostKind) -> Option<UiListenerId> {
        self.handles.insert(ListenerSlot {
            canvas: self.canvas,
            element,
            host,
        })
    }

    fn remove(&mut self, args: UiCommandListenerId) -> bool {
        let Some(entry_slot) = self.handles.get(args.listener) else {
            return false;
        };
        if entry_slot.element != args.element || entry_slot.host != args.host {
            return false;
        }
        let Some(listeners) = self.nodes.get_mut(&slot(args.element)) else {
            return false;
        };
        let Some(index) = listeners
            .iter()
            .position(|entry| entry.listener == args.listener && entry.host == args.host)
        else {
            return false;
        };
        listeners.remove(index);
        if listeners.is_empty() {
            self.nodes.remove(&slot(args.element));
        }
        self.events = self.nodes.values().flatten().fold(UiEventSet::EMPTY, |events, entry| {
            events | UiEventSet::of(entry.event, entry.phase)
        });
        self.handles.remove(args.listener);
        true
    }

    pub(crate) fn drain_handles(&mut self) -> Vec<(UiListenerHostKind, UiListenerId)> {
        let mut retired = Vec::new();
        {
            let mut table = self.handles.lock();
            for entry in self.nodes.values().flatten() {
                table.remove(entry.listener.value());
                retired.push((entry.host, entry.listener));
            }
        }
        self.nodes.clear();
        self.events = UiEventSet::EMPTY;
        retired
    }
}

impl Drop for ListenerTable {
    fn drop(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let mut table = self.handles.lock();
        for entry in self.nodes.values().flatten() {
            table.remove(entry.listener.value());
        }
    }
}

impl MountedUIInstance {
    /// Install a listener on a live element and return its engine-minted generational id.
    pub fn add_event_listener(&mut self, mut registration: UiCommandListener) -> Result<UiListenerId, UiCommandError> {
        self.resolve(registration.element).map_err(|err| match err {
            crate::UIHandleRefusal::Stale => UiCommandError::StaleGeneration,
            _ => UiCommandError::UnknownElement,
        })?;
        if registration.event.payload_kind(registration.phase).is_none() {
            return Err(UiCommandError::TransactionRejected);
        }
        let listener = self
            .code_listeners
            .mint(registration.element, registration.host)
            .ok_or(UiCommandError::TransactionRejected)?;
        registration.listener = listener;
        self.code_listeners
            .nodes
            .entry(slot(registration.element))
            .or_default()
            .push(registration);
        self.code_listeners.events |= UiEventSet::of(registration.event, registration.phase);
        Ok(listener)
    }

    /// Remove an installed listener and release its handle-table slot.
    pub fn remove_event_listener(&mut self, registration: UiCommandListenerId) -> bool {
        self.code_listeners.remove(registration)
    }

    pub(super) fn has_code_listener(&self, source: &UIActionSource, key: UiEventKey, active_only: bool) -> bool {
        let matches = |element, capture: Option<bool>| {
            self.code_listeners.on(element).iter().any(|entry| {
                entry.event == key.id
                    && entry.phase == key.phase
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

    pub(super) fn needs_code_path(&self, key: UiEventKey) -> bool {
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
pub fn dispatch_next(world: &mut World) -> Option<(Entity, u64, UiDispatchOutcome)> {
    let queue = world.get_resource::<UIDocumentStore>()?.dispatch_queue.clone();
    if queue.dispatching() {
        return None;
    }
    let (id, pending) = queue.pending.lock().expect("UI dispatch queue").pop_front()?;
    queue.dispatching.store(true, Ordering::Relaxed);
    let _scope = Dispatching(&queue.dispatching);
    Some((pending.action.canvas, id, dispatch(world, pending)))
}

fn dispatch(world: &mut World, mut pending: PendingEvent) -> UiDispatchOutcome {
    let PendingEvent { action, source, arena } = &mut pending;
    if let Some(store) = world.get_resource::<UIDocumentStore>()
        && let Some(state) = store.get(action.canvas)
        && let Ok(node) = state.resolve(source.element)
    {
        source.listeners = UIActionSource::path(state, node, true).listeners;
    }
    let mut outcome = UiDispatchOutcome::default();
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
            UiDispatchPhase::Capture,
            arena,
            listeners,
            &mut outcome,
        );
        if outcome.propagation_stopped || ancestor.capture_stop.contains(key.id, key.phase) {
            return outcome;
        }
    }
    if let Some(listeners) = live_listeners(world, action, source, true, false) {
        deliver(
            world,
            action,
            source,
            UiDispatchPhase::Target,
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
            UiDispatchPhase::Target,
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
            UiDispatchPhase::Bubble,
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
    code: Vec<UiCommandListener>,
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
        .copied()
        .filter(|entry| {
            entry.event == action.key.id && entry.phase == action.key.phase && entry.options.capture.get() == capture
        })
        .collect();
    Some(Delivery { record, code })
}

fn deliver(
    world: &mut World,
    action: &UIAction,
    source: &UIActionSource,
    phase: UiDispatchPhase,
    arena: &[u8],
    delivery: Delivery,
    outcome: &mut UiDispatchOutcome,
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
    dispatch_calls(world, action, delivery.code, event, &arena, outcome);
}

fn dispatch_calls(
    world: &mut World,
    action: &UIAction,
    listeners: Vec<UiCommandListener>,
    event: UiActionEvent,
    arena: &[u8],
    outcome: &mut UiDispatchOutcome,
) {
    let mut listeners = listeners.as_slice();
    while let Some((first, rest)) = listeners.split_first() {
        if outcome.immediate_propagation_stopped {
            break;
        }
        let Some(host) = world
            .get_resource::<UiListenerHosts>()
            .and_then(|hosts| hosts.get(first.host))
        else {
            listeners = rest;
            continue;
        };
        let mut count = 1;
        if first.host == acacia_ui_api::UiListenerHostKind::Managed && !first.options.once.get() {
            count += rest
                .iter()
                .take_while(|entry| entry.host == first.host && !entry.options.once.get())
                .count();
        }
        let batch = &listeners[..count];
        listeners = &listeners[count..];
        let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
            return;
        };
        let Some(state) = store.get_mut(action.canvas) else {
            return;
        };
        if state.resolve(first.element).is_err() {
            return;
        }
        let calls: Vec<_> = batch
            .iter()
            .filter(|entry| state.code_listeners.on(entry.element).contains(entry))
            .map(|entry| UiListenerCall {
                listener: entry.listener,
                options: entry.options,
                action: event,
                arena,
            })
            .collect();
        if calls.is_empty() {
            continue;
        }
        if first.options.once.get() {
            state.remove_event_listener(UiCommandListenerId {
                command: first.command,
                element: first.element,
                listener: first.listener,
                host: first.host,
            });
        }
        host.dispatch(world, &calls, outcome);
        if first.options.once.get() {
            host.remove(world, first.listener);
        }
    }
}
