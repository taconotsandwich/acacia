//! Unified UI semantic action codec and helpers over [`EngineEventQueue`].
//!
//! UI actions are stored directly inside [`EngineEventQueue`] under the `0x0500`
//! UI domain block (`0x0500..=0x05FF`) as canonical `[FfiUIEvent][tail]` bytes
//! encoded by `acacia_ui_api::event_codec`.

pub mod dispatch;

use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2, WindowId};
use dispatch::PendingEvent;

use acacia_events::{
    EngineEventEntry, EngineEventQueue, EventBlock, EventDraft, EventId, EventPhase, FfiEngineEvent, entity_to_u64,
    u64_to_entity,
};
use acacia_ui_api::engine::{UIActionEventInit, event_from_action};
use acacia_ui_api::event_codec::{decode_ui_event, encode_ui_event};
use acacia_ui_api::{
    UIActionCommand, UIActionDrag, UIActionKey, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIActionPopup,
    UIActionScroll, UIActionWheel, UICollectionKey, UIDispatchPhase, UIEvent, UIEventId, UIEventKey, UIEventPhase,
    UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIPropertyId,
};

/// How many frames of events the unified queue retains (re-exported for UI tests).
pub const UI_RETAINED_ACTION_FRAMES: usize = acacia_events::RETAINED_EVENT_FRAMES;

/// Largest byte arena one frame's UI action payloads may occupy.
pub const UI_ACTION_FRAME_ARENA_BYTES: usize = acacia_events::MAX_FRAME_ARENA_BYTES;

/// Maximum UI actions recorded in a single frame.
const UI_ACTION_MAX_COUNT: usize = 16_384;

/// Decoded UI action fields reconstructed from an [`EngineEventQueue`] entry.
#[derive(Clone, Debug, PartialEq)]
pub struct UIDecodedAction {
    pub event: UIEventId,
    pub phase: UIEventPhase,
    pub subject: u32,
    pub frame: u64,
    pub sequence: u64,
    pub window: WindowId,
    pub source: u64,
    pub origin: u64,
    pub modifiers: UIActionModifiers,
    pub payload: UIActionPayload,
    pub authored_id: String,
    pub collection_view: u64,
    pub collection_key: Option<UICollectionKey>,
    pub dispatch_phase: UIDispatchPhase,
}

impl UIDecodedAction {
    /// Event identifier and stage.
    pub const fn what(&self) -> (UIEventId, UIEventPhase) {
        (self.event, self.phase)
    }

    /// Property edited by an input or change event.
    pub const fn edited(&self) -> Option<UIPropertyId> {
        match (self.event, self.phase) {
            (UIEventId::Input | UIEventId::Change, UIEventPhase::End) => Some(UIPropertyId::new(self.subject)),
            _ => None,
        }
    }

    /// Property committed by a change event.
    pub const fn changed(&self) -> Option<UIPropertyId> {
        match (self.event, self.phase) {
            (UIEventId::Change, UIEventPhase::End) => Some(UIPropertyId::new(self.subject)),
            _ => None,
        }
    }
}

/// One published UI event with the runtime coordinates a direct in-process
/// consumer addresses it by.
#[derive(Clone, Debug, PartialEq)]
pub struct UIActionRecord {
    pub canvas: Entity,
    pub node: Entity,
    pub event: UIDecodedAction,
}

/// The target element one event is addressed to, together with its ancestor
/// chain from direct parent to outermost root.
#[derive(Clone, Debug)]
pub struct UIActionSource {
    pub node: Entity,
    pub authored_id: String,
    pub collection: Option<(Entity, crate::UISelectionKey)>,
    pub ancestors: Vec<Entity>,
}

impl Default for UIActionSource {
    fn default() -> Self {
        Self {
            node: Entity::PLACEHOLDER,
            authored_id: String::new(),
            collection: None,
            ancestors: Vec::new(),
        }
    }
}

/// Whether an active code listener hears this event on the mounted path.
pub fn has_listener(
    world: &acacia_ecs::World,
    instance: &crate::MountedUIInstance,
    node: Entity,
    key: UIEventKey,
) -> bool {
    instance.has_code_listener_on_node(world, node, key, true)
}

/// Scoped writer over [`EngineEventQueue`] for UI passes publishing events.
/// Holds no persistent queue or retained frames.
pub struct UIActionSink<'a> {
    queue: &'a mut EngineEventQueue,
    pending: Option<u64>,
}

impl<'a> UIActionSink<'a> {
    pub fn new(queue: &'a mut EngineEventQueue) -> Self {
        Self { queue, pending: None }
    }

    pub fn queue(&self) -> &EngineEventQueue {
        self.queue
    }

    pub fn push(
        &mut self,
        canvas: Entity,
        source: UIActionSource,
        window: WindowId,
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
            origin: source.node,
        };
        deliver_source_to_queue(self.queue, &source, &action, UIDispatchPhase::Target)
    }

    /// Dispatch one event directly from `instance`, queuing for code listeners
    /// when any listener hears the event or emitting one target record directly.
    #[allow(clippy::too_many_arguments)]
    pub fn push_node(
        &mut self,
        world: &acacia_ecs::World,
        instance: &crate::mounted::MountedUIInstance,
        canvas: Entity,
        node: Entity,
        window: WindowId,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool {
        self.pending = None;
        if instance.dispatch_queue.dispatching() || instance.has_code_listener_on_node(world, node, key, false) {
            let source = UIActionSource::new(world, instance, node);
            return self.push_mounted(world, instance, canvas, source, window, key, modifiers, payload);
        }
        let action = UIAction {
            canvas,
            window,
            key,
            modifiers,
            payload,
            origin: node,
        };
        self.deliver_node(world, instance, &action)
    }

    /// Publish an event whose source was captured before a state transition.
    #[allow(clippy::too_many_arguments)]
    pub fn push_mounted(
        &mut self,
        world: &acacia_ecs::World,
        instance: &crate::MountedUIInstance,
        canvas: Entity,
        source: UIActionSource,
        window: WindowId,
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
            origin: source.node,
        };
        if !deliver_source_to_queue(self.queue, &source, &action, UIDispatchPhase::Target) {
            return false;
        }
        if instance.dispatch_queue.dispatching() || instance.has_code_listener(world, &source, key, false) {
            let cancelable = key.id.cancelable(key.phase) && instance.has_code_listener(world, &source, key, true);
            let id = instance.dispatch_queue.push(PendingEvent { action, source });
            self.pending = cancelable.then_some(id);
        }
        true
    }

    /// The last publication's pending ID if an active listener can cancel it.
    pub fn pending_default(&self) -> Option<u64> {
        self.pending
    }

    pub fn current_frame_actions(&self) -> Vec<UIActionRecord> {
        self.queue.current_frame_ui_actions()
    }
}

/// One wire-encoded UI event drained from [`EngineEventQueue`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIEventWireRecord {
    pub canvas: Entity,
    pub frame: u64,
    pub sequence: u64,
    pub wire: Vec<u8>,
}

/// Extension helpers reading and writing UI `0x0500` events inside [`EngineEventQueue`].
pub trait UIActionQueueExt {
    fn push_ui_action(
        &mut self,
        canvas: Entity,
        source: UIActionSource,
        window: WindowId,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool;

    fn ui_frame(&self) -> u64;
    fn ui_actions(&self) -> Vec<UIActionRecord>;
    fn current_frame_ui_actions(&self) -> Vec<UIActionRecord>;
    fn ui_events_since(&self, cursor: u64, canvas: Option<Entity>) -> (u64, Vec<UIEvent>);
    fn ui_event_wire_since(&self, cursor: u64, canvas: Option<Entity>) -> (u64, Vec<UIEventWireRecord>);
}

impl UIActionQueueExt for EngineEventQueue {
    fn push_ui_action(
        &mut self,
        canvas: Entity,
        source: UIActionSource,
        window: WindowId,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        payload: UIActionPayload,
    ) -> bool {
        let mut sink = UIActionSink::new(self);
        sink.push(canvas, source, window, key, modifiers, payload)
    }

    fn ui_frame(&self) -> u64 {
        self.frame()
    }

    fn ui_actions(&self) -> Vec<UIActionRecord> {
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter_map(decode_ui_action_entry)
            .collect()
    }

    fn current_frame_ui_actions(&self) -> Vec<UIActionRecord> {
        let frame = self.frame();
        self.iter_from(EventBlock::UI_MASK, 0)
            .filter(|entry| entry.record.frame == frame)
            .filter_map(decode_ui_action_entry)
            .collect()
    }

    fn ui_events_since(&self, cursor: u64, canvas: Option<Entity>) -> (u64, Vec<UIEvent>) {
        let next = self.next_cursor();
        let mut out = Vec::new();
        for entry in self.iter_from(EventBlock::UI_MASK, cursor) {
            if entry.record.sequence < cursor {
                continue;
            }
            let producer = u64_to_entity(entry.record.source_entity);
            if canvas.is_some_and(|wanted| wanted != producer) {
                continue;
            }
            if let Ok(event) = decode_ui_event(
                entry.payload,
                Some(producer),
                Some(entry.record.frame),
                Some(entry.record.sequence),
            ) {
                out.push(event);
            }
        }
        (next, out)
    }

    fn ui_event_wire_since(&self, cursor: u64, canvas: Option<Entity>) -> (u64, Vec<UIEventWireRecord>) {
        let next = self.next_cursor();
        let mut out = Vec::new();
        for entry in self.iter_from(EventBlock::UI_MASK, cursor) {
            if entry.record.sequence < cursor {
                continue;
            }
            let producer = u64_to_entity(entry.record.source_entity);
            if canvas.is_some_and(|wanted| wanted != producer) {
                continue;
            }
            out.push(UIEventWireRecord {
                canvas: producer,
                frame: entry.record.frame,
                sequence: entry.record.sequence,
                wire: entry.payload.to_vec(),
            });
        }
        (next, out)
    }
}

/// Decodes one stored engine event entry from the UI block (`0x0500..=0x05FF`)
/// into a [`UIActionRecord`].
pub fn decode_ui_action_entry(entry: EngineEventEntry<'_>) -> Option<UIActionRecord> {
    decode_ui_engine_record(entry.record, entry.payload)
}

/// Decodes an [`FfiEngineEvent`] record and canonical `[FfiUIEvent][tail]`
/// payload from the UI block (`0x0500..=0x05FF`).
pub fn decode_ui_engine_record(record: &FfiEngineEvent, payload: &[u8]) -> Option<UIActionRecord> {
    if EventBlock::base(EventId(record.event_id)) != EventBlock::UI {
        return None;
    }
    let event_id = UIEventId::from_u32(u32::from(record.event_id - EventBlock::UI))?;
    let phase = engine_phase_to_ui_phase(record.phase)?;
    let canvas = u64_to_entity(record.source_entity);
    let ui_event = decode_ui_event(payload, Some(canvas), Some(record.frame), Some(record.sequence)).ok()?;
    let node = if record.u32_3 == 0 {
        Entity::PLACEHOLDER
    } else {
        Entity::new(record.u32_2, record.u32_3)
    };
    let action_payload = action_payload_from_ui_event(&ui_event, [record.f32_0, record.f32_1]);
    Some(UIActionRecord {
        canvas,
        node,
        event: UIDecodedAction {
            event: event_id,
            phase,
            subject: ui_event.subject(),
            frame: record.frame,
            sequence: record.sequence,
            window: ui_event.window(),
            source: entity_to_u64(ui_event.current_target()),
            origin: entity_to_u64(ui_event.target()),
            modifiers: ui_event.modifiers(),
            payload: UIActionPayload::new(action_payload),
            authored_id: ui_event.authored_id().to_owned(),
            collection_view: ui_event.collection_view().map_or(0, entity_to_u64),
            collection_key: ui_event.collection_key().cloned(),
            dispatch_phase: ui_event.dispatch_phase(),
        },
    })
}

fn action_payload_from_ui_event(event: &UIEvent, drag_delta: [f32; 2]) -> UIActionPayloadData {
    if let Some(p) = event.as_pointer() {
        return UIActionPayloadData::Pointer(UIPointerFacts {
            pointer: p.pointer_id,
            pointer_type: p.pointer_type,
            button: p.button,
            buttons: p.buttons,
            window_x: p.client_x,
            window_y: p.client_y,
            delta_x: p.movement_x,
            delta_y: p.movement_y,
            pressure: p.pressure,
            click_count: p.click_count,
        });
    }
    if let Some(kb) = event.as_keyboard() {
        return UIActionPayloadData::Key(UIActionKey {
            key: kb.key.clone(),
            repeat: kb.repeat,
        });
    }
    if let Some(focus) = event.as_focus() {
        return UIActionPayloadData::Focus(focus.related_target.map_or(0, entity_to_u64));
    }
    if let Some(input) = event.as_input() {
        return UIActionPayloadData::Value(input.value.clone());
    }
    if let Some(wheel) = event.as_wheel() {
        return UIActionPayloadData::Wheel(UIActionWheel {
            facts: UIPointerFacts {
                pointer: UIPointerId::NONE,
                pointer_type: UIPointerType::Mouse,
                button: UIPointerButton::None,
                buttons: UIPointerButtons::NONE,
                window_x: wheel.client_x,
                window_y: wheel.client_y,
                delta_x: 0.0,
                delta_y: 0.0,
                pressure: 0.0,
                click_count: 0,
            },
            delta_x: wheel.delta_x,
            delta_y: wheel.delta_y,
            delta_mode: wheel.delta_mode,
        });
    }
    if let Some(drag) = event.as_drag() {
        return UIActionPayloadData::Drag(UIActionDrag {
            source: entity_to_u64(drag.source),
            target: drag.drop_target.map_or(0, entity_to_u64),
            facts: UIPointerFacts {
                pointer: UIPointerId::NONE,
                pointer_type: UIPointerType::Mouse,
                button: UIPointerButton::None,
                buttons: UIPointerButtons::NONE,
                window_x: drag.client_x,
                window_y: drag.client_y,
                delta_x: drag_delta[0],
                delta_y: drag_delta[1],
                pressure: 0.0,
                click_count: 0,
            },
            value: drag.value.clone(),
        });
    }
    if let Some(toggle) = event.as_toggle() {
        return UIActionPayloadData::Popup(UIActionPopup {
            popup: entity_to_u64(toggle.popup),
            reason: toggle.reason,
        });
    }
    if let Some(cmd) = event.as_command() {
        return UIActionPayloadData::Command(UIActionCommand {
            action: cmd.command,
            argument: cmd.argument.clone(),
        });
    }
    if let Some([delta_x, delta_y]) = event.scroll_delta().map(Vector2::to_array) {
        return UIActionPayloadData::Scroll(UIActionScroll { delta_x, delta_y });
    }
    UIActionPayloadData::None
}

pub(super) struct UIAction {
    pub(super) canvas: Entity,
    pub(super) window: WindowId,
    pub(super) key: UIEventKey,
    pub(super) modifiers: UIActionModifiers,
    pub(super) payload: UIActionPayload,
    pub(super) origin: Entity,
}

#[derive(Clone, Copy)]
struct BorrowedSource<'a> {
    node: Entity,
    authored_id: &'a str,
    collection: Option<(Entity, &'a crate::UISelectionKey)>,
}

impl<'a> From<&'a UIActionSource> for BorrowedSource<'a> {
    fn from(source: &'a UIActionSource) -> Self {
        Self {
            node: source.node,
            authored_id: &source.authored_id,
            collection: source.collection.as_ref().map(|(view, key)| (*view, key)),
        }
    }
}

fn deliver_source_to_queue(
    queue: &mut EngineEventQueue,
    source: &UIActionSource,
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
) -> bool {
    deliver_borrowed_to_queue(queue, BorrowedSource::from(source), action, dispatch_phase)
}

impl UIActionSink<'_> {
    fn deliver_node(
        &mut self,
        world: &acacia_ecs::World,
        instance: &crate::mounted::MountedUIInstance,
        action: &UIAction,
    ) -> bool {
        let node = action.origin;
        let collection_root = instance.projected_item(node).and_then(|(view_idx, item)| {
            let projection = instance.collections.projection(view_idx)?;
            let root = projection.mounted[item].1.root;
            let view_element = instance.collection_views[view_idx].element;
            let guard = world.get::<crate::components::UIElement>(root)?;
            Some((view_element, guard))
        });
        let collection = collection_root
            .as_ref()
            .and_then(|(view_element, guard)| Some((*view_element, guard.item_key.as_ref()?)));
        let element_guard = world.get::<crate::components::UIElement>(node);
        let authored_id = element_guard
            .as_deref()
            .and_then(crate::components::UIElement::authored_id)
            .unwrap_or("");
        let target = BorrowedSource {
            node,
            authored_id,
            collection,
        };
        deliver_borrowed_to_queue(self.queue, target, action, UIDispatchPhase::Target)
    }
}

fn to_api_collection_key(key: &crate::UISelectionKey) -> UICollectionKey {
    match key {
        crate::UISelectionKey::Integer(value) => UICollectionKey::Integer(*value),
        crate::UISelectionKey::Text(value) => UICollectionKey::Text(value.clone()),
    }
}

pub(super) fn ui_event_for_delivery(
    frame: u64,
    sequence: u64,
    current_target: Entity,
    target_source: &UIActionSource,
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
) -> Option<UIEvent> {
    let (collection_view, collection_key) = match &target_source.collection {
        Some((view, key)) => (Some(*view), Some(to_api_collection_key(key))),
        None => (None, None),
    };
    event_from_action(UIActionEventInit {
        canvas: action.canvas,
        frame,
        sequence,
        window: action.window,
        target: action.origin,
        current_target,
        dispatch_phase,
        key: action.key,
        modifiers: action.modifiers,
        authored_id: target_source.authored_id.clone(),
        collection_view,
        collection_key,
        payload: action.payload.data(),
    })
}

fn deliver_borrowed_to_queue(
    queue: &mut EngineEventQueue,
    source: BorrowedSource<'_>,
    action: &UIAction,
    dispatch_phase: UIDispatchPhase,
) -> bool {
    if queue.open_records_len() >= UI_ACTION_MAX_COUNT {
        return false;
    }
    let (collection_view, collection_key) = match source.collection {
        Some((view, key)) => (Some(view), Some(to_api_collection_key(key))),
        None => (None, None),
    };
    let Some(ui_event) = event_from_action(UIActionEventInit {
        canvas: action.canvas,
        frame: queue.frame(),
        sequence: queue.next_cursor(),
        window: action.window,
        target: action.origin,
        current_target: source.node,
        dispatch_phase,
        key: action.key,
        modifiers: action.modifiers,
        authored_id: source.authored_id.to_owned(),
        collection_view,
        collection_key,
        payload: action.payload.data(),
    }) else {
        return false;
    };
    let Ok(encoded) = encode_ui_event(&ui_event) else {
        return false;
    };
    if queue.open_arena_len().saturating_add(encoded.len()) > UI_ACTION_FRAME_ARENA_BYTES {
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
    draft.source_id = entity_to_u64(source.node);
    draft.target_id = entity_to_u64(action.origin);
    draft.subject_u64 = u64::from(action.key.subject);
    draft.u64_aux = action.window.value();
    draft.u32_0 = action.key.subject;
    draft.u32_1 = action.modifiers.bits();
    draft.u32_2 = source.node.index();
    draft.u32_3 = source.node.generation();
    if let UIActionPayloadData::Drag(drag) = action.payload.data() {
        if !drag.facts.delta_x.is_finite() || !drag.facts.delta_y.is_finite() {
            return false;
        }
        draft.f32_0 = drag.facts.delta_x;
        draft.f32_1 = drag.facts.delta_y;
    }

    queue
        .push_with_arena(draft, |writer| writer.write_bytes(&encoded))
        .is_some()
}

const fn ui_phase_to_engine_phase(phase: UIEventPhase) -> EventPhase {
    match phase {
        UIEventPhase::Start => EventPhase::Start,
        UIEventPhase::Update => EventPhase::Update,
        UIEventPhase::End => EventPhase::End,
        UIEventPhase::Cancel => EventPhase::Cancel,
    }
}

const fn engine_phase_to_ui_phase(phase: u8) -> Option<UIEventPhase> {
    match phase {
        0 => Some(UIEventPhase::Start),
        1 => Some(UIEventPhase::Update),
        2 => Some(UIEventPhase::End),
        3 => Some(UIEventPhase::Cancel),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/action_stream/mod.rs"]
mod tests;
