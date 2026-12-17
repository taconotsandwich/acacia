//! Unified UI semantic action codec and helpers over [`EngineEventQueue`].
//!
//! UI actions are stored directly inside [`EngineEventQueue`] under the `0x0500`
//! UI domain block (`0x0500..=0x05FF`). This module provides zero-retention
//! staging helpers (`UIActionSink`) and non-draining cursor/codec helpers
//! (`UIActionQueueExt`, `action_batch`) without maintaining any secondary
//! stream resource in the ECS world.

mod arena;
pub mod dispatch;

use arena::{LocalArena, copy_collection_key, copy_payload, slice_bytes, slice_str};
use dispatch::PendingEvent;

use acacia_core::Entity;
use acacia_events::{
    EngineEventEntry, EngineEventQueue, EventBlock, EventDraft, EventId, EventPhase, FfiEngineEvent, entity_to_u64,
    u64_to_entity,
};
use acacia_ui_api::{
    AbiDecodeError, AbiType, UI_ABI_MAX_ACTION_COUNT, UIActionBatch, UIActionCommand, UIActionCursor,
    UIActionCursorOverrun, UIActionDrag, UIActionEvent, UIActionModifiers, UIActionPayload, UIActionPayloadData,
    UIActionReadError, UIActionReadErrorData, UICollectionKey, UIDispatchPhase, UIElementId, UIEventKey, UIEventPhase,
    UIEventSet, UIMessageRootKind, UIMessageWriter, UIOptionActionReadError, UIOptionCollectionKey, UIOptionElementId,
    UIOptionValue, UISliceRef, UIStringRef, UIValue, UIValueData,
};

/// How many frames of events the unified queue retains (re-exported for UI tests).
pub const UI_RETAINED_ACTION_FRAMES: usize = acacia_events::RETAINED_EVENT_FRAMES;

/// Largest byte arena one frame's UI action payloads may occupy.
pub const UI_ACTION_FRAME_ARENA_BYTES: usize = acacia_events::MAX_FRAME_ARENA_BYTES;

/// One published UI action with the runtime coordinates a direct in-process
/// consumer addresses it by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIActionRecord {
    pub canvas: Entity,
    pub node: u32,
    pub event: UIActionEvent,
}

/// The element one action is addressed to: the node a direct in-process
/// consumer reads, and the handle every language surface reads.
#[derive(Clone, Debug)]
pub struct UIActionSource {
    pub node: u32,
    pub element: UIElementId,
    pub authored_id: String,
    pub collection: Option<(UIElementId, crate::UISelectionKey)>,
    pub stop: UIEventSet,
    pub listeners: Vec<UIActionListener>,
}

/// An ancestor on the path between the root and the element an action happened at.
#[derive(Clone, Debug, Default)]
pub struct UIActionListener {
    pub hears: UIEventSet,
    pub hears_capture: UIEventSet,
    pub capture_stop: UIEventSet,
    pub source: UIActionSource,
}

impl Default for UIActionSource {
    fn default() -> Self {
        Self {
            node: 0,
            element: UIElementId::NONE,
            authored_id: String::new(),
            collection: None,
            stop: UIEventSet::EMPTY,
            listeners: Vec::new(),
        }
    }
}

/// Whether an active code listener hears this event on the mounted path.
pub fn has_listener(instance: &crate::MountedUIInstance, node: u32, key: UIEventKey) -> bool {
    instance.needs_code_path(key) && instance.has_code_listener(&UIActionSource::new(instance, node), key, true)
}

/// The sequences a reader can be served: from `oldest`, produced in
/// `oldest_frame`, up to but not including `next`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UIActionWindow {
    pub oldest: u64,
    pub oldest_frame: u64,
    pub next: u64,
}

/// Scoped staging writer over [`EngineEventQueue`] for UI passes that intern
/// strings/slices before publishing one or more [`UIActionEvent`] records.
/// Holds no persistent queue or retained frames.
pub struct UIActionSink<'a> {
    queue: &'a mut EngineEventQueue,
    staging: Vec<u8>,
    scratch_ancestors: Vec<u32>,
    scratch_arena: Vec<u8>,
    pending: Option<u64>,
}

impl<'a> UIActionSink<'a> {
    pub fn new(queue: &'a mut EngineEventQueue) -> Self {
        Self {
            queue,
            staging: Vec::new(),
            scratch_ancestors: Vec::new(),
            scratch_arena: Vec::new(),
            pending: None,
        }
    }

    pub fn queue(&self) -> &EngineEventQueue {
        self.queue
    }

    pub fn push_text(&mut self, text: &str) -> Option<UIStringRef> {
        if text.is_empty() {
            return Some(UIStringRef::EMPTY);
        }
        let projected = self
            .queue
            .open_arena_len()
            .saturating_add(self.staging.len())
            .saturating_add(text.len())
            .saturating_add(<UIActionEvent as AbiType>::ABI_SIZE as usize);
        if projected > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        let offset = self.staging.len() as u32;
        self.staging.extend_from_slice(text.as_bytes());
        Some(UIStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    pub fn push_slice<T: AbiType>(&mut self, values: &[T]) -> Option<UISliceRef<T>> {
        if values.is_empty() {
            return Some(UISliceRef::EMPTY);
        }
        let align = T::ABI_ALIGN as usize;
        let start = self.staging.len().div_ceil(align) * align;
        let size = T::ABI_SIZE as usize;
        let end = start.checked_add(values.len().checked_mul(size)?)?;
        let projected = self
            .queue
            .open_arena_len()
            .saturating_add(end)
            .saturating_add(<UIActionEvent as AbiType>::ABI_SIZE as usize);
        if projected > UI_ACTION_FRAME_ARENA_BYTES {
            return None;
        }
        self.staging.resize(end, 0);
        for (value, bytes) in values.iter().zip(self.staging[start..].chunks_exact_mut(size)) {
            value.abi_write(bytes);
        }
        Some(UISliceRef::new(start as u32, values.len() as u32))
    }

    pub fn push(
        &mut self,
        canvas: Entity,
        source: UIActionSource,
        window: u64,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool {
        self.pending = None;
        let action = UIAction {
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
                    UIDispatchPhase::Capture,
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
            UIDispatchPhase::Target,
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
                    UIDispatchPhase::Bubble,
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
        instance: &crate::mounted::MountedUIInstance,
        canvas: Entity,
        node: u32,
        window: u64,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool {
        self.pending = None;
        if instance.needs_code_path(key) || instance.dispatch_queue.dispatching() {
            let source = UIActionSource::new(instance, node);
            return self.push_mounted(instance, canvas, source, window, key, modifiers, payload);
        }
        let dom = instance.dom();
        let origin = instance.identify(node);
        instance.note_cue_target(origin, key);
        let action = UIAction {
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
                        UIDispatchPhase::Capture,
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
            UIDispatchPhase::Target,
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
                    UIDispatchPhase::Bubble,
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

    /// Publish an action whose source was captured before a state transition.
    #[allow(clippy::too_many_arguments)]
    pub fn push_mounted(
        &mut self,
        instance: &crate::MountedUIInstance,
        canvas: Entity,
        source: UIActionSource,
        window: u64,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool {
        self.pending = None;
        if instance.dispatch_queue.dispatching()
            || (instance.needs_code_path(key) && instance.has_code_listener(&source, key, false))
        {
            if key.id.payload_kind(key.phase) != Some(payload.kind()) {
                return false;
            }
            let action = UIAction {
                canvas,
                window,
                key,
                modifiers,
                payload,
                origin: source.element,
            };
            let cancelable = key.id.cancelable(key.phase) && instance.has_code_listener(&source, key, true);
            let id = instance.dispatch_queue.push(PendingEvent {
                action,
                source,
                arena: self.staging.clone(),
            });
            self.pending = cancelable.then_some(id);
            return true;
        }
        instance.note_cue_target(source.element, key);
        self.push(canvas, source, window, key, modifiers, payload)
    }

    /// The last publication's pending ID if an active listener can cancel it.
    pub fn pending_default(&self) -> Option<u64> {
        self.pending
    }

    pub fn current_frame_actions(&self) -> Vec<UIActionRecord> {
        self.queue.current_frame_ui_actions()
    }
}

/// Extension helpers reading and writing UI `0x0500` events inside [`EngineEventQueue`].
pub trait UIActionQueueExt {
    fn push_ui_action(
        &mut self,
        canvas: Entity,
        source: UIActionSource,
        window: u64,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool;

    fn ui_action_window(&self) -> UIActionWindow;
    fn ui_oldest_cursor(&self) -> u64;
    fn ui_oldest_frame(&self) -> u64;
    fn ui_next_cursor(&self) -> u64;
    fn ui_frame(&self) -> u64;
    fn ui_actions(&self) -> Vec<UIActionRecord>;
    fn ui_actions_with_arena(&self) -> Vec<(UIActionRecord, &[u8])>;
    fn current_frame_ui_actions(&self) -> Vec<UIActionRecord>;
    fn read_ui_actions(&self, cursor: UIActionCursor, canvas: Option<Entity>) -> Result<Vec<u8>, AbiDecodeError>;
}

impl UIActionQueueExt for EngineEventQueue {
    fn push_ui_action(
        &mut self,
        canvas: Entity,
        source: UIActionSource,
        window: u64,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool {
        let mut sink = UIActionSink::new(self);
        sink.push(canvas, source, window, key, modifiers, payload)
    }

    fn ui_action_window(&self) -> UIActionWindow {
        UIActionWindow {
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

    fn ui_actions(&self) -> Vec<UIActionRecord> {
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter_map(|entry| decode_ui_action_entry(entry).map(|(record, _)| record))
            .collect()
    }

    fn ui_actions_with_arena(&self) -> Vec<(UIActionRecord, &[u8])> {
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter_map(decode_ui_action_entry)
            .collect()
    }

    fn current_frame_ui_actions(&self) -> Vec<UIActionRecord> {
        let frame = self.frame();
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter(|entry| entry.record.frame == frame)
            .filter_map(|entry| decode_ui_action_entry(entry).map(|(record, _)| record))
            .collect()
    }

    fn read_ui_actions(&self, cursor: UIActionCursor, canvas: Option<Entity>) -> Result<Vec<u8>, AbiDecodeError> {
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
/// [`UIActionRecord`] alongside its trailing self-contained payload arena slice.
pub fn decode_ui_action_entry(entry: EngineEventEntry<'_>) -> Option<(UIActionRecord, &'_ [u8])> {
    decode_ui_engine_record(entry.record, entry.payload)
}

/// Decodes an [`FfiEngineEvent`] record and arena payload from the UI block (`0x0500..=0x05FF`).
pub fn decode_ui_engine_record<'a>(record: &FfiEngineEvent, payload: &'a [u8]) -> Option<(UIActionRecord, &'a [u8])> {
    if EventBlock::base(EventId(record.event_id)) != EventBlock::UI {
        return None;
    }
    const EVENT_BYTES: usize = <UIActionEvent as AbiType>::ABI_SIZE as usize;
    if payload.len() < EVENT_BYTES {
        return None;
    }
    let mut event = UIActionEvent::abi_read(&payload[..EVENT_BYTES]).ok()?;
    event.frame = record.frame;
    event.sequence = record.sequence;
    Some((
        UIActionRecord {
            canvas: u64_to_entity(record.source_entity),
            node: record.u32_2,
            event,
        },
        &payload[EVENT_BYTES..],
    ))
}

/// Encodes one [`UIActionRecord`] and its local payload arena into an [`EventDraft`] and byte buffer
/// ready for `EngineEventQueue` or off-thread `UIPresentationProxy` FFI draining.
pub fn encode_ui_event_for_engine_arena(
    canvas: Entity,
    node: u32,
    action: &UIActionEvent,
    source_arena: &[u8],
) -> Option<(EventDraft, Vec<u8>)> {
    let mut arena = LocalArena::default();
    let authored_str = slice_str(source_arena, action.authored_id).ok()?;
    let authored_id = arena.push_str(authored_str)?;
    let collection_key = match action.collection_key.get() {
        Some(key) => UIOptionCollectionKey::some(copy_collection_key(key, source_arena, &mut arena)?),
        None => UIOptionCollectionKey::none(),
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

    const EVENT_BYTES: usize = <UIActionEvent as AbiType>::ABI_SIZE as usize;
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

struct UIAction {
    canvas: Entity,
    window: u64,
    key: UIEventKey,
    modifiers: UIActionModifiers,
    payload: UIActionPayload,
    origin: UIElementId,
}

#[derive(Clone, Copy)]
struct BorrowedSource<'a> {
    node: u32,
    element: UIElementId,
    authored_id: &'a str,
    collection: Option<(UIElementId, &'a crate::UISelectionKey)>,
}

impl<'a> From<&'a UIActionSource> for BorrowedSource<'a> {
    fn from(source: &'a UIActionSource) -> Self {
        Self {
            node: source.node,
            element: source.element,
            authored_id: &source.authored_id,
            collection: source.collection.as_ref().map(|(view, key)| (*view, key)),
        }
    }
}

fn deliver_source_to_queue(
    queue: &mut EngineEventQueue,
    scratch_arena: &mut Vec<u8>,
    source: &UIActionSource,
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
    staging: &[u8],
) -> bool {
    deliver_borrowed_to_queue(
        queue,
        scratch_arena,
        BorrowedSource::from(source),
        action,
        dispatch_phase,
        staging,
    )
}

fn deliver_node_to_queue(
    queue: &mut EngineEventQueue,
    scratch_arena: &mut Vec<u8>,
    instance: &crate::mounted::MountedUIInstance,
    node: u32,
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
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
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
    staging: &[u8],
) -> bool {
    if queue.open_records_len() >= UI_ABI_MAX_ACTION_COUNT as usize {
        return false;
    }
    let bytes = std::mem::take(scratch_arena);
    let Some((event, bytes)) = action_for_source(
        queue.frame(),
        queue.next_cursor(),
        source,
        action,
        dispatch_phase,
        staging,
        bytes,
    ) else {
        return false;
    };
    let result = (|| -> bool {
        const EVENT_BYTES: usize = <UIActionEvent as AbiType>::ABI_SIZE as usize;
        if queue.open_arena_len() + EVENT_BYTES + bytes.len() > UI_ACTION_FRAME_ARENA_BYTES {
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
                writer.write_bytes(&event_bytes) && writer.write_bytes(&bytes)
            })
            .is_some()
    })();
    *scratch_arena = bytes;
    result
}

fn action_for_source(
    frame: u64,
    sequence: u64,
    source: BorrowedSource<'_>,
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
    staging: &[u8],
    mut bytes: Vec<u8>,
) -> Option<(UIActionEvent, Vec<u8>)> {
    let event = UIActionEvent::new(
        frame,
        sequence,
        action.window,
        source.element,
        action.key,
        action.modifiers,
        action.payload,
    )?;
    bytes.clear();
    let mut arena = LocalArena { bytes };
    let authored_id = arena.push_str(source.authored_id)?;
    let (collection_view, collection_key) = match source.collection {
        Some((view, key)) => {
            let key = match key {
                crate::UISelectionKey::Integer(value) => UICollectionKey::integer(*value),
                crate::UISelectionKey::Text(value) => {
                    let text = arena.push_str(value)?;
                    UICollectionKey::text(text)
                }
            };
            (UIOptionElementId::some(view), UIOptionCollectionKey::some(key))
        }
        None => (UIOptionElementId::none(), UIOptionCollectionKey::none()),
    };
    let payload = copy_payload(action.payload, staging, &mut arena)?;

    let mut event = event;
    event.origin = action.origin;
    event.authored_id = authored_id;
    event.collection_view = collection_view;
    event.collection_key = collection_key;
    event.payload = payload;
    event.dispatch_phase = dispatch_phase;

    Some((event, arena.bytes))
}

const fn ui_phase_to_engine_phase(phase: UIEventPhase) -> EventPhase {
    match phase {
        UIEventPhase::Start => EventPhase::Start,
        UIEventPhase::Update => EventPhase::Update,
        UIEventPhase::End => EventPhase::End,
        UIEventPhase::Cancel => EventPhase::Cancel,
    }
}

fn encodes(event: &UIActionEvent) -> bool {
    const SIZE: usize = <UIActionEvent as AbiType>::ABI_SIZE as usize;
    let mut bytes = [0u8; SIZE];
    event.abi_write(&mut bytes);
    UIActionEvent::abi_read(&bytes).is_ok()
}

/// Answer a read of `records` from `cursor` as one `ActionBatch` message.
pub fn action_batch<'a>(
    window: UIActionWindow,
    cursor: UIActionCursor,
    canvas: Option<Entity>,
    records: impl Iterator<Item = (Entity, &'a UIActionEvent, &'a [u8])>,
) -> Result<Vec<u8>, AbiDecodeError> {
    let next = UIActionCursor::new(window.next);
    if cursor.value() > window.next {
        return error_batch(cursor, next, UIActionReadErrorData::InvalidCursor);
    }
    if cursor.value() < window.oldest {
        return error_batch(
            cursor,
            next,
            UIActionReadErrorData::CursorOverrun(UIActionCursorOverrun {
                oldest_available: UIActionCursor::new(window.oldest),
                oldest_frame: window.oldest_frame,
            }),
        );
    }

    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    let mut events = Vec::new();
    for (producer, event, arena) in records {
        if event.sequence < cursor.value() {
            continue;
        }
        if canvas.is_some_and(|wanted| wanted != producer) {
            continue;
        }
        events.push(UIActionEvent {
            payload: rewrite_payload(event.payload, arena, &mut writer)?,
            authored_id: rewrite_str(event.authored_id, arena, &mut writer)?,
            collection_key: match event.collection_key.get() {
                Some(key) => UIOptionCollectionKey::some(rewrite_key(key, arena, &mut writer)?),
                None => UIOptionCollectionKey::none(),
            },
            ..*event
        });
    }
    let events = writer.push_list(&events)?;
    writer.finish(&UIActionBatch {
        first_cursor: cursor,
        next_cursor: next,
        error: UIOptionActionReadError::none(),
        events,
    })
}

fn error_batch(
    first: UIActionCursor,
    next: UIActionCursor,
    error: UIActionReadErrorData,
) -> Result<Vec<u8>, AbiDecodeError> {
    UIMessageWriter::new(UIMessageRootKind::ActionBatch).finish(&UIActionBatch {
        first_cursor: first,
        next_cursor: next,
        error: UIOptionActionReadError::some(UIActionReadError::new(error)),
        events: UISliceRef::EMPTY,
    })
}

fn rewrite_payload(
    payload: UIActionPayload,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UIActionPayload, AbiDecodeError> {
    let data = match payload.data()? {
        UIActionPayloadData::Value(value) => UIActionPayloadData::Value(rewrite_value(value, arena, writer)?),
        UIActionPayloadData::Command(command) => UIActionPayloadData::Command(UIActionCommand {
            action: command.action,
            argument: rewrite_option_value(command.argument, arena, writer)?,
        }),
        UIActionPayloadData::Drag(drag) => UIActionPayloadData::Drag(UIActionDrag {
            value: rewrite_value(drag.value, arena, writer)?,
            ..drag
        }),
        UIActionPayloadData::None
        | UIActionPayloadData::Mount(_)
        | UIActionPayloadData::Pointer(_)
        | UIActionPayloadData::Scroll(_)
        | UIActionPayloadData::Pinch(_)
        | UIActionPayloadData::Focus(_)
        | UIActionPayloadData::Popup(_)
        | UIActionPayloadData::Wheel(_) => return Ok(payload),
    };
    Ok(UIActionPayload::new(data))
}

pub fn rewrite_str(
    text: UIStringRef,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UIStringRef, AbiDecodeError> {
    if text.is_empty() {
        return Ok(UIStringRef::EMPTY);
    }
    let text = slice_str(arena, text)?;
    writer.push_str(text)
}

pub fn rewrite_value(value: UIValue, arena: &[u8], writer: &mut UIMessageWriter) -> Result<UIValue, AbiDecodeError> {
    Ok(match value.data()? {
        UIValueData::Text(text) => UIValue::new(UIValueData::Text(rewrite_str(text, arena, writer)?)),
        UIValueData::CollectionKey(key) => UIValue::new(UIValueData::CollectionKey(rewrite_key(key, arena, writer)?)),
        UIValueData::CollectionKeys(keys) => {
            UIValue::new(UIValueData::CollectionKeys(rewrite_keys(keys, arena, writer)?))
        }
        _ => value,
    })
}

fn rewrite_option_value(
    value: UIOptionValue,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UIOptionValue, AbiDecodeError> {
    match value.get() {
        Some(value) => Ok(UIOptionValue::some(rewrite_value(value, arena, writer)?)),
        None => Ok(UIOptionValue::none()),
    }
}

pub fn rewrite_key(
    key: UICollectionKey,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UICollectionKey, AbiDecodeError> {
    Ok(UICollectionKey {
        text: rewrite_str(key.text, arena, writer)?,
        ..key
    })
}

pub fn rewrite_keys(
    keys: UISliceRef<UICollectionKey>,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UISliceRef<UICollectionKey>, AbiDecodeError> {
    if keys.is_empty() {
        return Ok(UISliceRef::EMPTY);
    }
    let size = <UICollectionKey as AbiType>::ABI_SIZE;
    let mut copied = Vec::with_capacity(keys.count() as usize);
    for index in 0..keys.count() {
        let offset = keys
            .offset()
            .checked_add(index.checked_mul(size).ok_or(AbiDecodeError::ArenaOutOfBounds {
                what: "action selection keys",
                offset: keys.offset(),
                len: size,
            })?)
            .ok_or(AbiDecodeError::ArenaOutOfBounds {
                what: "action selection keys",
                offset: keys.offset(),
                len: size,
            })?;
        let bytes = slice_bytes(arena, offset, size, "action selection keys")?;
        copied.push(rewrite_key(
            <UICollectionKey as AbiType>::abi_read(bytes)?,
            arena,
            writer,
        )?);
    }
    writer.push_list(&copied)
}

#[cfg(test)]
#[path = "tests/action_stream/mod.rs"]
mod tests;
