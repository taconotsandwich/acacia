//! Unified UI semantic action codec and helpers over [`EngineEventQueue`].
//!
//! UI actions are stored directly inside [`EngineEventQueue`] under the `0x0500`
//! UI domain block (`0x0500..=0x05FF`). This module provides zero-retention
//! staging helpers (`UiActionSink`) and non-draining cursor/codec helpers
//! (`UiActionQueueExt`, `action_batch`) without maintaining any secondary
//! stream resource in the ECS world.

use acacia_core::Entity;
use acacia_events::{
    EngineEventEntry, EngineEventQueue, EventBlock, EventDraft, EventId, EventPhase, FfiEngineEvent, entity_to_u64,
    u64_to_entity,
};
use acacia_ui_api::{
    AbiError, AbiType, UI_ABI_MAX_ACTION_COUNT, UiActionBatch, UiActionCommand, UiActionCursor, UiActionCursorOverrun,
    UiActionDrag, UiActionEvent, UiActionModifiers, UiActionPayload, UiActionPayloadData, UiActionReadError,
    UiActionReadErrorData, UiCollectionKey, UiDispatchPhase, UiElementId, UiEventKey, UiEventPhase, UiEventSet,
    UiMessageRootKind, UiMessageWriter, UiOptionActionReadError, UiOptionCollectionKey, UiOptionElementId,
    UiOptionValue, UiSliceRef, UiStringRef, UiValue, UiValueData,
};

/// How many frames of events the unified queue retains (re-exported for UI tests).
pub const UI_RETAINED_ACTION_FRAMES: usize = acacia_events::RETAINED_EVENT_FRAMES;

/// Largest byte arena one frame's UI action payloads may occupy.
pub const UI_ACTION_FRAME_ARENA_BYTES: usize = acacia_events::MAX_FRAME_ARENA_BYTES;

/// One published UI action with the runtime coordinates a direct in-process
/// consumer addresses it by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiActionRecord {
    pub canvas: Entity,
    pub node: u32,
    pub event: UiActionEvent,
}

/// The element one action is addressed to: the node a direct in-process
/// consumer reads, and the handle every language surface reads.
#[derive(Clone, Debug)]
pub struct UiActionSource {
    pub node: u32,
    pub element: UiElementId,
    pub authored_id: String,
    pub collection: Option<(UiElementId, crate::UiSelectionKey)>,
    pub stop: UiEventSet,
    pub listeners: Vec<UiActionListener>,
}

/// An ancestor on the path between the root and the element an action happened at.
#[derive(Clone, Debug, Default)]
pub struct UiActionListener {
    pub hears: UiEventSet,
    pub hears_capture: UiEventSet,
    pub capture_stop: UiEventSet,
    pub source: UiActionSource,
}

impl Default for UiActionSource {
    fn default() -> Self {
        Self {
            node: 0,
            element: UiElementId::NONE,
            authored_id: String::new(),
            collection: None,
            stop: UiEventSet::EMPTY,
            listeners: Vec::new(),
        }
    }
}

/// Whether a listener hears `key` dispatched at `node`, on the path
/// [`UiActionSink::push_node`] walks: an ancestor naming it in
/// `acacia-on-capture` before a capture stop, `node` itself naming it, or,
/// when the event bubbles, an ancestor naming it in `acacia-on` before a stop.
///
/// Naming an event there is what registers a listener for it, as
/// `addEventListener` does on the web, and only a listener can cancel what a
/// cancelable event goes on to do. A record reaches its target whether or
/// not one is named, but nothing that merely reads the stream cancels it.
pub fn has_listener(instance: &crate::mounted::MountedUiInstance, node: u32, key: UiEventKey) -> bool {
    let dom = instance.dom();
    let (id, phase) = (key.id, key.phase);
    if !dom.any_on_events.contains(id, phase) && !dom.any_capture_events.contains(id, phase) {
        return false;
    }
    let view = instance.view();
    let mut ancestors = Vec::new();
    let mut ancestor = view.live_node(node).and_then(|live| live.parent());
    while let Some(index) = ancestor {
        let Some(live) = view.live_node(index) else {
            break;
        };
        if !live.node().is_select_picker {
            ancestors.push(index);
        }
        ancestor = live.parent();
    }
    for &index in ancestors.iter().rev() {
        let authored = &dom.nodes[index as usize];
        if authored.capture_events.contains(id, phase) {
            return true;
        }
        if authored.capture_stop_events.contains(id, phase) {
            return false;
        }
    }
    let target = &dom.nodes[node as usize];
    if target.on_events.contains(id, phase) || target.capture_events.contains(id, phase) {
        return true;
    }
    if !id.bubbles(phase) || target.stop_events.contains(id, phase) {
        return false;
    }
    for &index in &ancestors {
        let authored = &dom.nodes[index as usize];
        if authored.on_events.contains(id, phase) {
            return true;
        }
        if authored.stop_events.contains(id, phase) {
            return false;
        }
    }
    false
}

/// The sequences a reader can be served: from `oldest`, produced in
/// `oldest_frame`, up to but not including `next`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiActionWindow {
    pub oldest: u64,
    pub oldest_frame: u64,
    pub next: u64,
}

/// Scoped staging writer over [`EngineEventQueue`] for UI passes that intern
/// strings/slices before publishing one or more [`UiActionEvent`] records.
/// Holds no persistent queue or retained frames.
pub struct UiActionSink<'a> {
    queue: &'a mut EngineEventQueue,
    staging: Vec<u8>,
    scratch_ancestors: Vec<u32>,
    scratch_arena: Vec<u8>,
}

impl<'a> UiActionSink<'a> {
    pub fn new(queue: &'a mut EngineEventQueue) -> Self {
        Self {
            queue,
            staging: Vec::new(),
            scratch_ancestors: Vec::new(),
            scratch_arena: Vec::new(),
        }
    }

    pub fn queue(&self) -> &EngineEventQueue {
        self.queue
    }

    pub fn push_text(&mut self, text: &str) -> Option<UiStringRef> {
        if text.is_empty() {
            return Some(UiStringRef::EMPTY);
        }
        let projected = self
            .queue
            .open_arena_len()
            .saturating_add(self.staging.len())
            .saturating_add(text.len())
            .saturating_add(<UiActionEvent as AbiType>::ABI_SIZE as usize);
        if projected > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        let offset = self.staging.len() as u32;
        self.staging.extend_from_slice(text.as_bytes());
        Some(UiStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    pub fn push_slice<T: AbiType>(&mut self, values: &[T]) -> Option<UiSliceRef<T>> {
        if values.is_empty() {
            return Some(UiSliceRef::EMPTY);
        }
        let align = T::ABI_ALIGN as usize;
        let start = self.staging.len().div_ceil(align) * align;
        let size = T::ABI_SIZE as usize;
        let end = start.checked_add(values.len().checked_mul(size)?)?;
        let projected = self
            .queue
            .open_arena_len()
            .saturating_add(end)
            .saturating_add(<UiActionEvent as AbiType>::ABI_SIZE as usize);
        if projected > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        self.staging.resize(end, 0);
        for (value, bytes) in values.iter().zip(self.staging[start..].chunks_exact_mut(size)) {
            value.abi_write(bytes);
        }
        Some(UiSliceRef::new(start as u32, values.len() as u32))
    }

    pub fn push(
        &mut self,
        canvas: Entity,
        source: UiActionSource,
        window: u64,
        key: UiEventKey,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> bool {
        let action = UiAction {
            canvas,
            window,
            key,
            modifiers,
            payload,
            origin: source.element,
        };
        // Phase 1: capture (outermost ancestor to parent of target).
        for listener in source.listeners.iter().rev() {
            if listener.hears_capture.contains(key.id, key.phase)
                && !deliver_source_to_queue(
                    self.queue,
                    &mut self.scratch_arena,
                    &listener.source,
                    &action,
                    UiDispatchPhase::Capture,
                    &self.staging,
                )
            {
                return false;
            }
            if listener.capture_stop.contains(key.id, key.phase) {
                return true;
            }
        }
        // Phase 2: target.
        if !deliver_source_to_queue(
            self.queue,
            &mut self.scratch_arena,
            &source,
            &action,
            UiDispatchPhase::Target,
            &self.staging,
        ) {
            return false;
        }
        if source.stop.contains(key.id, key.phase) || !key.id.bubbles(key.phase) {
            return true;
        }
        // Phase 3: bubble (parent to outermost ancestor).
        for listener in &source.listeners {
            if listener.hears.contains(key.id, key.phase)
                && !deliver_source_to_queue(
                    self.queue,
                    &mut self.scratch_arena,
                    &listener.source,
                    &action,
                    UiDispatchPhase::Bubble,
                    &self.staging,
                )
            {
                break;
            }
            if listener.source.stop.contains(key.id, key.phase) {
                break;
            }
        }
        true
    }

    /// Dispatch one action directly from `instance` without cloning ancestor
    /// snapshots, reusing scratch buffers across pushes in the frame.
    #[allow(clippy::too_many_arguments)]
    pub fn push_node(
        &mut self,
        instance: &crate::mounted::MountedUiInstance,
        canvas: Entity,
        node: u32,
        window: u64,
        key: UiEventKey,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> bool {
        let dom = instance.dom();
        let origin = instance.identify(node);
        let action = UiAction {
            canvas,
            window,
            key,
            modifiers,
            payload,
            origin,
        };
        let bubbles = key.id.bubbles(key.phase);
        let need_capture = dom.any_capture_events.contains(key.id, key.phase)
            || dom.any_capture_stop_events.contains(key.id, key.phase);
        let need_bubble = bubbles
            && (dom.any_on_events.contains(key.id, key.phase) || dom.any_stop_events.contains(key.id, key.phase));

        self.scratch_ancestors.clear();
        if need_capture || need_bubble {
            let view = instance.view();
            let mut ancestor = view.live_node(node).and_then(|live| live.parent());
            while let Some(index) = ancestor {
                let Some(live) = view.live_node(index) else {
                    break;
                };
                if !live.node().is_select_picker {
                    self.scratch_ancestors.push(index);
                }
                ancestor = live.parent();
            }
        }

        // Phase 1: capture (outermost ancestor to parent of target).
        if need_capture {
            for i in (0..self.scratch_ancestors.len()).rev() {
                let index = self.scratch_ancestors[i];
                let authored = &dom.nodes[index as usize];
                if authored.capture_events.contains(key.id, key.phase)
                    && !deliver_node_to_queue(
                        self.queue,
                        &mut self.scratch_arena,
                        instance,
                        index,
                        &action,
                        UiDispatchPhase::Capture,
                        &self.staging,
                    )
                {
                    return false;
                }
                if authored.capture_stop_events.contains(key.id, key.phase) {
                    return true;
                }
            }
        }

        // Phase 2: target.
        if !deliver_node_to_queue(
            self.queue,
            &mut self.scratch_arena,
            instance,
            node,
            &action,
            UiDispatchPhase::Target,
            &self.staging,
        ) {
            return false;
        }
        if !need_bubble || dom.nodes[node as usize].stop_events.contains(key.id, key.phase) {
            return true;
        }

        // Phase 3: bubble (parent to outermost ancestor).
        for i in 0..self.scratch_ancestors.len() {
            let index = self.scratch_ancestors[i];
            let authored = &dom.nodes[index as usize];
            if authored.on_events.contains(key.id, key.phase)
                && !deliver_node_to_queue(
                    self.queue,
                    &mut self.scratch_arena,
                    instance,
                    index,
                    &action,
                    UiDispatchPhase::Bubble,
                    &self.staging,
                )
            {
                break;
            }
            if authored.stop_events.contains(key.id, key.phase) {
                break;
            }
        }
        true
    }

    pub fn current_frame_actions(&self) -> Vec<UiActionRecord> {
        self.queue.current_frame_ui_actions()
    }
}

/// Extension helpers reading and writing UI `0x0500` events inside [`EngineEventQueue`].
pub trait UiActionQueueExt {
    fn push_ui_action(
        &mut self,
        canvas: Entity,
        source: UiActionSource,
        window: u64,
        key: UiEventKey,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> bool;

    fn ui_action_window(&self) -> UiActionWindow;
    fn ui_oldest_cursor(&self) -> u64;
    fn ui_oldest_frame(&self) -> u64;
    fn ui_next_cursor(&self) -> u64;
    fn ui_frame(&self) -> u64;
    fn ui_actions(&self) -> Vec<UiActionRecord>;
    fn ui_actions_with_arena(&self) -> Vec<(UiActionRecord, &[u8])>;
    fn current_frame_ui_actions(&self) -> Vec<UiActionRecord>;
    fn read_ui_actions(&self, cursor: UiActionCursor, canvas: Option<Entity>) -> Result<Vec<u8>, AbiError>;
}

impl UiActionQueueExt for EngineEventQueue {
    fn push_ui_action(
        &mut self,
        canvas: Entity,
        source: UiActionSource,
        window: u64,
        key: UiEventKey,
        modifiers: UiActionModifiers,
        payload: UiActionPayload,
    ) -> bool {
        let mut sink = UiActionSink::new(self);
        sink.push(canvas, source, window, key, modifiers, payload)
    }

    fn ui_action_window(&self) -> UiActionWindow {
        UiActionWindow {
            oldest: self.oldest_cursor(),
            oldest_frame: self.oldest_frame(),
            next: self.next_cursor(),
        }
    }

    fn ui_oldest_cursor(&self) -> u64 {
        self.oldest_cursor()
    }

    fn ui_oldest_frame(&self) -> u64 {
        self.oldest_frame()
    }

    fn ui_next_cursor(&self) -> u64 {
        self.next_cursor()
    }

    fn ui_frame(&self) -> u64 {
        self.frame()
    }

    fn ui_actions(&self) -> Vec<UiActionRecord> {
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter_map(|entry| decode_ui_action_entry(entry).map(|(record, _)| record))
            .collect()
    }

    fn ui_actions_with_arena(&self) -> Vec<(UiActionRecord, &[u8])> {
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter_map(decode_ui_action_entry)
            .collect()
    }

    fn current_frame_ui_actions(&self) -> Vec<UiActionRecord> {
        let frame = self.frame();
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter(|entry| entry.record.frame == frame)
            .filter_map(|entry| decode_ui_action_entry(entry).map(|(record, _)| record))
            .collect()
    }

    fn read_ui_actions(&self, cursor: UiActionCursor, canvas: Option<Entity>) -> Result<Vec<u8>, AbiError> {
        let decoded = self.ui_actions_with_arena();
        action_batch(
            self.ui_action_window(),
            cursor,
            canvas,
            decoded
                .iter()
                .map(|(record, arena)| (record.canvas, &record.event, *arena)),
        )
    }
}

/// Decodes one stored engine event entry from the UI block (`0x0500..=0x05FF`) into its
/// [`UiActionRecord`] alongside its trailing self-contained payload arena slice.
pub fn decode_ui_action_entry(entry: EngineEventEntry<'_>) -> Option<(UiActionRecord, &'_ [u8])> {
    decode_ui_engine_record(entry.record, entry.payload)
}

/// Decodes an [`FfiEngineEvent`] record and arena payload from the UI block (`0x0500..=0x05FF`).
pub fn decode_ui_engine_record<'a>(record: &FfiEngineEvent, payload: &'a [u8]) -> Option<(UiActionRecord, &'a [u8])> {
    if EventBlock::base(EventId(record.event_id)) != EventBlock::UI {
        return None;
    }
    const EVENT_BYTES: usize = <UiActionEvent as AbiType>::ABI_SIZE as usize;
    if payload.len() < EVENT_BYTES {
        return None;
    }
    let mut event = UiActionEvent::abi_read(&payload[..EVENT_BYTES]).ok()?;
    event.frame = record.frame;
    event.sequence = record.sequence;
    Some((
        UiActionRecord {
            canvas: u64_to_entity(record.source_entity),
            node: record.u32_2,
            event,
        },
        &payload[EVENT_BYTES..],
    ))
}

/// Encodes one [`UiActionRecord`] and its local payload arena into an [`EventDraft`] and byte buffer
/// ready for `EngineEventQueue` or off-thread `UiPresentationProxy` FFI draining.
pub fn encode_ui_event_for_engine_arena(
    canvas: Entity,
    node: u32,
    action: &UiActionEvent,
    source_arena: &[u8],
) -> Option<(EventDraft, Vec<u8>)> {
    let mut arena = LocalArena::default();
    let authored_str = slice_str(source_arena, action.authored_id).ok()?;
    let authored_id = arena.push_str(authored_str)?;
    let collection_key = match action.collection_key.get() {
        Some(key) => UiOptionCollectionKey::some(copy_collection_key(key, source_arena, &mut arena)?),
        None => UiOptionCollectionKey::none(),
    };
    let payload = copy_payload(action.payload, source_arena, &mut arena)?;

    let mut copied = *action;
    copied.authored_id = authored_id;
    copied.collection_key = collection_key;
    copied.payload = payload;
    copied.frame = 0;
    copied.sequence = 0;

    if !encodes(&copied) {
        return None;
    }

    const EVENT_BYTES: usize = <UiActionEvent as AbiType>::ABI_SIZE as usize;
    let mut out = Vec::with_capacity(EVENT_BYTES + arena.bytes.len());
    out.resize(EVENT_BYTES, 0);
    copied.abi_write(&mut out[..EVENT_BYTES]);
    out.extend_from_slice(&arena.bytes);

    let mut draft = EventDraft::new(
        EventId(EventBlock::UI + action.event as u16),
        ui_phase_to_engine_phase(action.phase),
    );
    draft.source_entity = canvas;
    draft.source_id = action.source.slot;
    draft.target_id = action.origin.slot;
    draft.subject_u64 = u64::from(action.subject);
    draft.u64_aux = action.window;
    draft.u32_0 = action.subject;
    draft.u32_1 = action.modifiers.bits();
    draft.u32_2 = node;
    draft.u32_3 = action.source.generation;
    let _ = entity_to_u64(canvas);
    Some((draft, out))
}

struct UiAction {
    canvas: Entity,
    window: u64,
    key: UiEventKey,
    modifiers: UiActionModifiers,
    payload: UiActionPayload,
    origin: UiElementId,
}

struct BorrowedSource<'a> {
    node: u32,
    element: UiElementId,
    authored_id: &'a str,
    collection: Option<(UiElementId, &'a crate::UiSelectionKey)>,
}

fn deliver_source_to_queue(
    queue: &mut EngineEventQueue,
    scratch_arena: &mut Vec<u8>,
    source: &UiActionSource,
    action: &UiAction,
    dispatch_phase: UiDispatchPhase,
    staging: &[u8],
) -> bool {
    let target = BorrowedSource {
        node: source.node,
        element: source.element,
        authored_id: &source.authored_id,
        collection: source.collection.as_ref().map(|(view, key)| (*view, key)),
    };
    deliver_borrowed_to_queue(queue, scratch_arena, target, action, dispatch_phase, staging)
}

fn deliver_node_to_queue(
    queue: &mut EngineEventQueue,
    scratch_arena: &mut Vec<u8>,
    instance: &crate::mounted::MountedUiInstance,
    node: u32,
    action: &UiAction,
    dispatch_phase: UiDispatchPhase,
    staging: &[u8],
) -> bool {
    let view = instance.view();
    let authored = view.node(node);
    let collection = instance.projected_item(node).and_then(|(view_idx, item)| {
        let projection = instance.collections.projection(view_idx)?;
        let root = projection.mounted[item].1.root;
        Some((
            instance.identify(instance.collection_views[view_idx].element),
            view.live_node(root)?.state().item_key.as_ref()?,
        ))
    });
    let authored_id = authored.local_id.as_deref().or(authored.id.as_deref()).unwrap_or("");
    let target = BorrowedSource {
        node,
        element: instance.identify(node),
        authored_id,
        collection,
    };
    deliver_borrowed_to_queue(queue, scratch_arena, target, action, dispatch_phase, staging)
}

fn deliver_borrowed_to_queue(
    queue: &mut EngineEventQueue,
    scratch_arena: &mut Vec<u8>,
    source: BorrowedSource<'_>,
    action: &UiAction,
    dispatch_phase: UiDispatchPhase,
    staging: &[u8],
) -> bool {
    if queue.open_records_len() >= UI_ABI_MAX_ACTION_COUNT as usize {
        return false;
    }
    let Some(base_event) = UiActionEvent::new(
        queue.frame(),
        queue.next_cursor(),
        action.window,
        source.element,
        action.key,
        action.modifiers,
        action.payload,
    ) else {
        return false;
    };

    scratch_arena.clear();
    let mut arena = LocalArena {
        bytes: std::mem::take(scratch_arena),
    };
    let result = (|| -> bool {
        let Some(authored_id) = arena.push_str(source.authored_id) else {
            return false;
        };
        let (collection_view, collection_key) = match source.collection {
            Some((view, key)) => {
                let key = match key {
                    crate::UiSelectionKey::Integer(value) => UiCollectionKey::integer(*value),
                    crate::UiSelectionKey::Text(value) => {
                        let Some(text) = arena.push_str(value) else {
                            return false;
                        };
                        UiCollectionKey::text(text)
                    }
                };
                (UiOptionElementId::some(view), UiOptionCollectionKey::some(key))
            }
            None => (UiOptionElementId::none(), UiOptionCollectionKey::none()),
        };
        let Some(payload) = copy_payload(action.payload, staging, &mut arena) else {
            return false;
        };

        let mut event = base_event;
        event.origin = action.origin;
        event.authored_id = authored_id;
        event.collection_view = collection_view;
        event.collection_key = collection_key;
        event.payload = payload;
        event.dispatch_phase = dispatch_phase;

        const EVENT_BYTES: usize = <UiActionEvent as AbiType>::ABI_SIZE as usize;
        if queue.open_arena_len() + EVENT_BYTES + arena.bytes.len() > UI_ACTION_FRAME_ARENA_BYTES {
            return false;
        }
        if !encodes(&event) {
            return false;
        }

        let mut draft = EventDraft::new(
            EventId(EventBlock::UI + action.key.id as u16),
            ui_phase_to_engine_phase(action.key.phase),
        );
        if let Some(row) = acacia_events::lookup_event_row(draft.id, draft.phase) {
            draft.value_shape = Some(row.shape);
        } else {
            return false;
        }
        draft.source_entity = action.canvas;
        draft.source_id = source.element.slot;
        draft.target_id = action.origin.slot;
        draft.subject_u64 = u64::from(action.key.subject);
        draft.u64_aux = action.window;
        draft.u32_0 = action.key.subject;
        draft.u32_1 = action.modifiers.bits();
        draft.u32_2 = source.node;
        draft.u32_3 = source.element.generation;

        let mut event_bytes = [0u8; EVENT_BYTES];
        event.abi_write(&mut event_bytes);
        queue
            .push_with_arena(draft, |writer| {
                writer.write_bytes(&event_bytes) && writer.write_bytes(&arena.bytes)
            })
            .is_some()
    })();
    *scratch_arena = arena.bytes;
    result
}

const fn ui_phase_to_engine_phase(phase: UiEventPhase) -> EventPhase {
    match phase {
        UiEventPhase::Start => EventPhase::Start,
        UiEventPhase::Update => EventPhase::Update,
        UiEventPhase::End => EventPhase::End,
        UiEventPhase::Cancel => EventPhase::Cancel,
    }
}

fn encodes(event: &UiActionEvent) -> bool {
    const SIZE: usize = <UiActionEvent as AbiType>::ABI_SIZE as usize;
    let mut bytes = [0u8; SIZE];
    event.abi_write(&mut bytes);
    UiActionEvent::abi_read(&bytes).is_ok()
}

#[derive(Default)]
struct LocalArena {
    bytes: Vec<u8>,
}

impl LocalArena {
    fn push_str(&mut self, text: &str) -> Option<UiStringRef> {
        if text.is_empty() {
            return Some(UiStringRef::EMPTY);
        }
        let end = self.bytes.len().checked_add(text.len())?;
        if end > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        let offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(text.as_bytes());
        Some(UiStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    fn push_slice<T: AbiType>(&mut self, values: &[T]) -> Option<UiSliceRef<T>> {
        if values.is_empty() {
            return Some(UiSliceRef::EMPTY);
        }
        let align = T::ABI_ALIGN as usize;
        let start = self.bytes.len().div_ceil(align) * align;
        let size = T::ABI_SIZE as usize;
        let end = start.checked_add(values.len().checked_mul(size)?)?;
        if end > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        self.bytes.resize(end, 0);
        for (value, slot) in values.iter().zip(self.bytes[start..].chunks_exact_mut(size)) {
            value.abi_write(slot);
        }
        Some(UiSliceRef::new(start as u32, values.len() as u32))
    }
}

fn slice_bytes<'a>(arena: &'a [u8], offset: u32, len: u32, what: &'static str) -> Result<&'a [u8], AbiError> {
    let start = offset as usize;
    let end = start
        .checked_add(len as usize)
        .ok_or(AbiError::ArenaOutOfBounds { what, offset, len })?;
    arena
        .get(start..end)
        .ok_or(AbiError::ArenaOutOfBounds { what, offset, len })
}

fn slice_str(arena: &[u8], text: UiStringRef) -> Result<&str, AbiError> {
    if text.is_empty() {
        return Ok("");
    }
    let bytes = slice_bytes(arena, text.offset, text.byte_len, "action text")?;
    core::str::from_utf8(bytes).map_err(|_| AbiError::InvalidUtf8 { what: "action text" })
}

fn copy_collection_key(key: UiCollectionKey, source: &[u8], out: &mut LocalArena) -> Option<UiCollectionKey> {
    let text = match slice_str(source, key.text) {
        Ok(s) => out.push_str(s)?,
        Err(_) => return None,
    };
    Some(UiCollectionKey { text, ..key })
}

fn copy_value(value: UiValue, source: &[u8], out: &mut LocalArena) -> Option<UiValue> {
    let data = value.data().ok()?;
    Some(match data {
        UiValueData::Text(text) => {
            let s = slice_str(source, text).ok()?;
            UiValue::new(UiValueData::Text(out.push_str(s)?))
        }
        UiValueData::CollectionKey(key) => {
            UiValue::new(UiValueData::CollectionKey(copy_collection_key(key, source, out)?))
        }
        UiValueData::CollectionKeys(keys) => {
            if keys.is_empty() {
                UiValue::new(UiValueData::CollectionKeys(UiSliceRef::EMPTY))
            } else {
                let size = <UiCollectionKey as AbiType>::ABI_SIZE;
                let mut copied = Vec::with_capacity(keys.count() as usize);
                for index in 0..keys.count() {
                    let offset = keys.offset().checked_add(index.checked_mul(size)?)?;
                    let bytes = slice_bytes(source, offset, size, "action selection keys").ok()?;
                    let key = <UiCollectionKey as AbiType>::abi_read(bytes).ok()?;
                    copied.push(copy_collection_key(key, source, out)?);
                }
                UiValue::new(UiValueData::CollectionKeys(out.push_slice(&copied)?))
            }
        }
        _ => value,
    })
}

fn copy_payload(payload: UiActionPayload, source: &[u8], out: &mut LocalArena) -> Option<UiActionPayload> {
    let data = match payload.data().ok()? {
        UiActionPayloadData::Value(value) => UiActionPayloadData::Value(copy_value(value, source, out)?),
        UiActionPayloadData::Command(command) => UiActionPayloadData::Command(UiActionCommand {
            action: command.action,
            argument: match command.argument.get() {
                Some(v) => UiOptionValue::some(copy_value(v, source, out)?),
                None => UiOptionValue::none(),
            },
        }),
        UiActionPayloadData::Drag(drag) => UiActionPayloadData::Drag(UiActionDrag {
            value: copy_value(drag.value, source, out)?,
            ..drag
        }),
        UiActionPayloadData::None
        | UiActionPayloadData::Mount(_)
        | UiActionPayloadData::Pointer(_)
        | UiActionPayloadData::Scroll(_)
        | UiActionPayloadData::Pinch(_)
        | UiActionPayloadData::Focus(_)
        | UiActionPayloadData::Popup(_)
        | UiActionPayloadData::Wheel(_) => return Some(payload),
    };
    Some(UiActionPayload::new(data))
}

/// Answer a read of `records` from `cursor` as one `ActionBatch` message.
pub fn action_batch<'a>(
    window: UiActionWindow,
    cursor: UiActionCursor,
    canvas: Option<Entity>,
    records: impl Iterator<Item = (Entity, &'a UiActionEvent, &'a [u8])>,
) -> Result<Vec<u8>, AbiError> {
    let next = UiActionCursor::new(window.next);
    if cursor.get() > window.next {
        return error_batch(cursor, next, UiActionReadErrorData::InvalidCursor);
    }
    if cursor.get() < window.oldest {
        return error_batch(
            cursor,
            next,
            UiActionReadErrorData::CursorOverrun(UiActionCursorOverrun {
                oldest_available: UiActionCursor::new(window.oldest),
                oldest_frame: window.oldest_frame,
            }),
        );
    }

    let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
    let mut events = Vec::new();
    for (producer, event, arena) in records {
        if event.sequence < cursor.get() {
            continue;
        }
        if canvas.is_some_and(|wanted| wanted != producer) {
            continue;
        }
        events.push(UiActionEvent {
            payload: rewrite_payload(event.payload, arena, &mut writer)?,
            authored_id: rewrite_str(event.authored_id, arena, &mut writer)?,
            collection_key: match event.collection_key.get() {
                Some(key) => UiOptionCollectionKey::some(rewrite_key(key, arena, &mut writer)?),
                None => UiOptionCollectionKey::none(),
            },
            ..*event
        });
    }
    let events = writer.push_list(&events)?;
    writer.finish(&UiActionBatch {
        first_cursor: cursor,
        next_cursor: next,
        error: UiOptionActionReadError::none(),
        events,
    })
}

fn error_batch(first: UiActionCursor, next: UiActionCursor, error: UiActionReadErrorData) -> Result<Vec<u8>, AbiError> {
    UiMessageWriter::new(UiMessageRootKind::ActionBatch).finish(&UiActionBatch {
        first_cursor: first,
        next_cursor: next,
        error: UiOptionActionReadError::some(UiActionReadError::new(error)),
        events: UiSliceRef::EMPTY,
    })
}

fn rewrite_payload(
    payload: UiActionPayload,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiActionPayload, AbiError> {
    let data = match payload.data()? {
        UiActionPayloadData::Value(value) => UiActionPayloadData::Value(rewrite_value(value, arena, writer)?),
        UiActionPayloadData::Command(command) => UiActionPayloadData::Command(UiActionCommand {
            action: command.action,
            argument: rewrite_option_value(command.argument, arena, writer)?,
        }),
        UiActionPayloadData::Drag(drag) => UiActionPayloadData::Drag(UiActionDrag {
            value: rewrite_value(drag.value, arena, writer)?,
            ..drag
        }),
        UiActionPayloadData::None
        | UiActionPayloadData::Mount(_)
        | UiActionPayloadData::Pointer(_)
        | UiActionPayloadData::Scroll(_)
        | UiActionPayloadData::Pinch(_)
        | UiActionPayloadData::Focus(_)
        | UiActionPayloadData::Popup(_)
        | UiActionPayloadData::Wheel(_) => return Ok(payload),
    };
    Ok(UiActionPayload::new(data))
}

pub fn rewrite_str(text: UiStringRef, arena: &[u8], writer: &mut UiMessageWriter) -> Result<UiStringRef, AbiError> {
    if text.is_empty() {
        return Ok(UiStringRef::EMPTY);
    }
    let text = slice_str(arena, text)?;
    writer.push_str(text)
}

pub fn rewrite_value(value: UiValue, arena: &[u8], writer: &mut UiMessageWriter) -> Result<UiValue, AbiError> {
    Ok(match value.data()? {
        UiValueData::Text(text) => UiValue::new(UiValueData::Text(rewrite_str(text, arena, writer)?)),
        UiValueData::CollectionKey(key) => UiValue::new(UiValueData::CollectionKey(rewrite_key(key, arena, writer)?)),
        UiValueData::CollectionKeys(keys) => {
            UiValue::new(UiValueData::CollectionKeys(rewrite_keys(keys, arena, writer)?))
        }
        _ => value,
    })
}

fn rewrite_option_value(
    value: UiOptionValue,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiOptionValue, AbiError> {
    match value.get() {
        Some(value) => Ok(UiOptionValue::some(rewrite_value(value, arena, writer)?)),
        None => Ok(UiOptionValue::none()),
    }
}

pub fn rewrite_key(
    key: UiCollectionKey,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiCollectionKey, AbiError> {
    Ok(UiCollectionKey {
        text: rewrite_str(key.text, arena, writer)?,
        ..key
    })
}

pub fn rewrite_keys(
    keys: UiSliceRef<UiCollectionKey>,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiSliceRef<UiCollectionKey>, AbiError> {
    if keys.is_empty() {
        return Ok(UiSliceRef::EMPTY);
    }
    let size = <UiCollectionKey as AbiType>::ABI_SIZE;
    let mut copied = Vec::with_capacity(keys.count() as usize);
    for index in 0..keys.count() {
        let offset = keys
            .offset()
            .checked_add(index.checked_mul(size).ok_or(AbiError::ArenaOutOfBounds {
                what: "action selection keys",
                offset: keys.offset(),
                len: size,
            })?)
            .ok_or(AbiError::ArenaOutOfBounds {
                what: "action selection keys",
                offset: keys.offset(),
                len: size,
            })?;
        let bytes = slice_bytes(arena, offset, size, "action selection keys")?;
        copied.push(rewrite_key(
            <UiCollectionKey as AbiType>::abi_read(bytes)?,
            arena,
            writer,
        )?);
    }
    writer.push_list(&copied)
}

#[cfg(test)]
#[path = "tests/action_stream/mod.rs"]
mod tests;
