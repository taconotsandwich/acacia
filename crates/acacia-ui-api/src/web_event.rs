//! DOM-style UI event types exposed to Rust and C# scripts.
//!
//! [`UIEvent`] is the single event type delivered to synchronous event
//! listeners and off-thread presentation handlers. Typed payload details are
//! accessed via [`UIEvent::as_pointer`], [`UIEvent::as_keyboard`],
//! [`UIEvent::as_focus`], [`UIEvent::as_input`], [`UIEvent::as_wheel`],
//! [`UIEvent::as_drag`], [`UIEvent::as_toggle`], and [`UIEvent::as_command`].

use acacia_core::Entity;
use acacia_events::{PropagationOutcome, u64_to_entity};

use crate::abi::{AbiDecodeError, AbiType};
use crate::action::{UIActionPayloadData, UIDispatchPhase, UIEventId, UIEventPhase, UIEventRecord, dom_event_name};
use crate::arena::UIStringRef;
use crate::ids::{UIActionId, UIPointerId, UIPropertyId};
use crate::input::{UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerType, UIWheelDeltaMode};
#[cfg(feature = "ecs")]
use crate::listener::{UIDispatchOutcome, UIListenerCall};
use crate::navigation::UIPopupReason;
use crate::presentation::{UICollectionKey, UIValue};

/// Pointer event data for `"pointerenter"`, `"pointermove"`, `"pointerleave"`,
/// `"pointerdown"`, `"pointerup"`, `"pointercancel"`, `"click"`, `"dblclick"`,
/// and `"contextmenu"`.
#[derive(Clone, Debug, PartialEq)]
pub struct PointerEvent {
    pub pointer_id: UIPointerId,
    pub pointer_type: UIPointerType,
    pub button: UIPointerButton,
    pub buttons: UIPointerButtons,
    pub client_x: f32,
    pub client_y: f32,
    pub movement_x: f32,
    pub movement_y: f32,
    pub pressure: f32,
    pub click_count: u32,
}

/// Keyboard event data for `"keydown"` and `"keyup"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardEvent {
    pub key: String,
    pub shift_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub meta_key: bool,
}

/// Focus event data for `"focus"`, `"blur"`, `"focusin"`, and `"focusout"`.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusEvent {
    pub related_target: Option<Entity>,
}

/// Control input and change event data for `"input"`, `"change"`, and input
/// `"cancel"`.
#[derive(Clone, Debug, PartialEq)]
pub struct InputEvent {
    pub property: UIPropertyId,
    pub value: UIValue,
}

/// Wheel event data for `"wheel"`.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelEvent {
    pub delta_x: f32,
    pub delta_y: f32,
    pub delta_mode: UIWheelDeltaMode,
    pub client_x: f32,
    pub client_y: f32,
}

/// Drag-and-drop event data for `"dragstart"`, `"drag"`, `"dragend"`,
/// `"dragenter"`, `"dragover"`, `"drop"`, and `"dragleave"`.
#[derive(Clone, Debug, PartialEq)]
pub struct DragEvent {
    pub source: Entity,
    pub drop_target: Option<Entity>,
    pub client_x: f32,
    pub client_y: f32,
    pub value: UIValue,
}

/// Popup and disclosure toggle event data for `"toggle"`.
#[derive(Clone, Debug, PartialEq)]
pub struct ToggleEvent {
    pub popup: Entity,
    pub is_open: bool,
    pub reason: UIPopupReason,
}

/// Command and form submission event data for `"command"`, `"submit"`, and
/// dialog `"cancel"`.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandEvent {
    pub command: UIActionId,
    pub argument: Option<UIValue>,
}

#[derive(Clone, Debug, PartialEq)]
enum UIEventDetail {
    None,
    Pointer(PointerEvent),
    Keyboard(KeyboardEvent),
    Focus(FocusEvent),
    Input(InputEvent),
    Wheel(WheelEvent),
    Drag(DragEvent),
    Toggle(ToggleEvent),
    Command(CommandEvent),
    Scroll([f32; 2]),
}

/// One DOM UI event delivered to a listener or off-thread handler.
#[derive(Clone, Debug, PartialEq)]
pub struct UIEvent {
    canvas: Entity,
    event_type: String,
    target: Entity,
    current_target: Entity,
    dispatch_phase: UIDispatchPhase,
    bubbles: bool,
    cancelable: bool,
    composed: bool,
    is_trusted: bool,
    frame: u64,
    sequence: u64,
    window: u64,
    modifiers: UIActionModifiers,
    authored_id: String,
    collection_view: Option<Entity>,
    collection_key: Option<UICollectionKey>,
    subject: u32,
    passive: bool,
    outcome: PropagationOutcome,
    detail: UIEventDetail,
}

impl UIEvent {
    /// Construct a synthetic (untrusted) DOM event for `Element::dispatch_event`.
    pub fn new(event_type: impl Into<String>, bubbles: bool, cancelable: bool) -> Self {
        Self {
            canvas: Entity::PLACEHOLDER,
            event_type: event_type.into(),
            target: Entity::PLACEHOLDER,
            current_target: Entity::PLACEHOLDER,
            dispatch_phase: UIDispatchPhase::Target,
            bubbles,
            cancelable,
            composed: false,
            is_trusted: false,
            frame: 0,
            sequence: 0,
            window: 0,
            modifiers: UIActionModifiers::EMPTY,
            authored_id: String::new(),
            collection_view: None,
            collection_key: None,
            subject: 0,
            passive: false,
            outcome: PropagationOutcome::default(),
            detail: UIEventDetail::None,
        }
    }

    /// Prepare a synthetic event for delivery on `canvas` / `target` during
    /// `dispatch_event`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_synthetic(
        &mut self,
        canvas: Entity,
        target: Entity,
        current_target: Entity,
        window: u64,
        authored_id: String,
        dispatch_phase: UIDispatchPhase,
        passive: bool,
        outcome: PropagationOutcome,
    ) {
        self.canvas = canvas;
        self.target = target;
        self.current_target = current_target;
        self.window = window;
        self.authored_id = authored_id;
        self.dispatch_phase = dispatch_phase;
        self.passive = passive;
        self.outcome = outcome;
    }

    /// Lowercase DOM event name (for example `"click"`, `"keydown"`, `"input"`).
    pub fn event_type(&self) -> &str {
        &self.event_type
    }

    /// Deepest element the event originated on.
    pub const fn target(&self) -> Entity {
        self.target
    }

    /// Element whose listener is currently handling the event.
    pub const fn current_target(&self) -> Entity {
        self.current_target
    }

    /// Which DOM dispatch phase delivered this event.
    pub const fn dispatch_phase(&self) -> UIDispatchPhase {
        self.dispatch_phase
    }

    /// Whether this event bubbles toward ancestors after the target phase.
    pub const fn bubbles(&self) -> bool {
        self.bubbles
    }

    /// Whether a non-passive listener may cancel this event's default action.
    pub const fn cancelable(&self) -> bool {
        self.cancelable
    }

    /// Whether this event is composed under DOM rules.
    pub const fn composed(&self) -> bool {
        self.composed
    }

    /// Whether a listener has canceled this event's default action.
    pub const fn default_prevented(&self) -> bool {
        self.outcome.default_prevented
    }

    /// Whether this event was synthesized by the engine rather than user code.
    pub const fn is_trusted(&self) -> bool {
        self.is_trusted
    }

    /// Frame number that produced this event.
    pub const fn frame(&self) -> u64 {
        self.frame
    }

    /// Window identifier that produced this event.
    pub const fn window(&self) -> u64 {
        self.window
    }

    /// Keyboard modifier flags held when this event occurred.
    pub const fn modifiers(&self) -> UIActionModifiers {
        self.modifiers
    }

    /// Authored `acacia-id` or `id` of the target element.
    pub fn authored_id(&self) -> &str {
        &self.authored_id
    }

    /// Collection view owning the target element, when it belongs to a
    /// projected collection item.
    pub const fn collection_view(&self) -> Option<Entity> {
        self.collection_view
    }

    /// Stable row key of the projected collection item containing the target
    /// element, if any.
    pub fn collection_key(&self) -> Option<&UICollectionKey> {
        self.collection_key.as_ref()
    }

    /// Subject identifier (property id for transitions/input/change, keyframes
    /// id for animations, or zero).
    pub const fn subject(&self) -> u32 {
        self.subject
    }

    /// Scroll delta `[delta_x, delta_y]` for `"scroll"` events.
    pub const fn scroll_delta(&self) -> Option<[f32; 2]> {
        match self.detail {
            UIEventDetail::Scroll(delta) => Some(delta),
            _ => None,
        }
    }

    /// Cancel the default action of a cancelable event (ignored for passive
    /// listeners or non-cancelable events).
    pub fn prevent_default(&mut self) {
        self.outcome.prevent_default(self.cancelable, self.passive);
    }

    /// Prevent the event from visiting subsequent nodes in capture or bubble
    /// phase.
    pub fn stop_propagation(&mut self) {
        self.outcome.stop_propagation();
    }

    /// Prevent any remaining listeners on the current node and all subsequent
    /// nodes from running.
    pub fn stop_immediate_propagation(&mut self) {
        self.outcome.stop_immediate_propagation();
    }

    /// Pointer details when this is a pointer event.
    pub fn as_pointer(&self) -> Option<&PointerEvent> {
        match &self.detail {
            UIEventDetail::Pointer(event) => Some(event),
            _ => None,
        }
    }

    /// Keyboard details when this is a keyboard event.
    pub fn as_keyboard(&self) -> Option<&KeyboardEvent> {
        match &self.detail {
            UIEventDetail::Keyboard(event) => Some(event),
            _ => None,
        }
    }

    /// Focus details when this is a focus event.
    pub fn as_focus(&self) -> Option<&FocusEvent> {
        match &self.detail {
            UIEventDetail::Focus(event) => Some(event),
            _ => None,
        }
    }

    /// Input/change details when this is an input or change event.
    pub fn as_input(&self) -> Option<&InputEvent> {
        match &self.detail {
            UIEventDetail::Input(event) => Some(event),
            _ => None,
        }
    }

    /// Wheel details when this is a wheel event.
    pub fn as_wheel(&self) -> Option<&WheelEvent> {
        match &self.detail {
            UIEventDetail::Wheel(event) => Some(event),
            _ => None,
        }
    }

    /// Drag-and-drop details when this is a drag event.
    pub fn as_drag(&self) -> Option<&DragEvent> {
        match &self.detail {
            UIEventDetail::Drag(event) => Some(event),
            _ => None,
        }
    }

    /// Popup/disclosure toggle details when this is a `"toggle"` event.
    pub fn as_toggle(&self) -> Option<&ToggleEvent> {
        match &self.detail {
            UIEventDetail::Toggle(event) => Some(event),
            _ => None,
        }
    }

    /// Command/submit details when this is a command or submit event.
    pub fn as_command(&self) -> Option<&CommandEvent> {
        match &self.detail {
            UIEventDetail::Command(event) => Some(event),
            _ => None,
        }
    }

    /// Canvas entity that produced this event.
    #[doc(hidden)]
    pub const fn canvas(&self) -> Entity {
        self.canvas
    }

    /// Monotonic queue sequence number for this event, or zero during
    /// synchronous listener dispatch.
    #[doc(hidden)]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Property edited by an `"input"` or `"change"` event.
    pub fn edited(&self) -> Option<UIPropertyId> {
        self.as_input().map(|input| input.property)
    }

    /// Property changed by a `"change"` event.
    pub fn changed(&self) -> Option<UIPropertyId> {
        (self.event_type == "change")
            .then(|| self.as_input().map(|input| input.property))
            .flatten()
    }

    /// Attach synchronous dispatch flags before invoking a listener.
    #[doc(hidden)]
    pub const fn with_dispatch_state(mut self, passive: bool, outcome: PropagationOutcome) -> Self {
        self.passive = passive;
        self.outcome = outcome;
        self
    }

    /// Current propagation outcome after listener execution.
    #[doc(hidden)]
    pub const fn propagation_outcome(&self) -> PropagationOutcome {
        self.outcome
    }

    /// Decode a synchronous listener delivery with its passive flag and current
    /// dispatch outcome.
    #[cfg(feature = "ecs")]
    #[doc(hidden)]
    pub fn from_listener_call(call: &UIListenerCall<'_>, outcome: &UIDispatchOutcome) -> Result<Self, AbiDecodeError> {
        let event = match call.synthetic {
            Some(synthetic) => synthetic.clone(),
            None => Self::from_wire(call.canvas, &call.action, call.arena)?,
        };
        Ok(event.with_dispatch_state(
            call.options.passive.get(),
            PropagationOutcome {
                default_prevented: outcome.default_prevented,
                propagation_stopped: outcome.propagation_stopped,
                immediate_propagation_stopped: outcome.immediate_propagation_stopped,
            },
        ))
    }

    /// Write back any propagation or default-prevention flags set during a
    /// synchronous listener callback.
    #[cfg(feature = "ecs")]
    #[doc(hidden)]
    pub fn write_dispatch_outcome(&self, outcome: &mut UIDispatchOutcome) {
        outcome.default_prevented |= self.outcome.default_prevented;
        outcome.propagation_stopped |= self.outcome.propagation_stopped;
        outcome.immediate_propagation_stopped |= self.outcome.immediate_propagation_stopped;
    }

    /// Decode a [`UIEvent`] from a validated wire [`UIEventRecord`] and its
    /// trailing local arena bytes.
    #[doc(hidden)]
    pub fn from_wire(canvas: Entity, record: &UIEventRecord, arena: &[u8]) -> Result<Self, AbiDecodeError> {
        let Some(name) = dom_event_name(record.event, record.phase) else {
            return Err(AbiDecodeError::PayloadKindMismatch {
                union_name: "UIActionPayload",
                kind: record.event.to_u32(),
                payload: "UIEventRecord",
            });
        };
        let authored_id = read_arena_str(arena, record.authored_id)?.to_owned();
        let collection_view = wire_optional_entity(record.collection_view);
        let collection_key = match record.collection_key.get() {
            Some(key) => Some(UICollectionKey::from_wire(key, arena)?),
            None => None,
        };
        let detail = decode_detail(record, arena)?;
        Ok(Self {
            canvas,
            event_type: name.to_owned(),
            target: u64_to_entity(record.origin),
            current_target: u64_to_entity(record.source),
            dispatch_phase: record.dispatch_phase,
            bubbles: record.event.bubbles(record.phase),
            cancelable: record.event.cancelable(record.phase),
            composed: record.event.composed(record.phase),
            is_trusted: true,
            frame: record.frame,
            sequence: record.sequence,
            window: record.window,
            modifiers: record.modifiers,
            authored_id,
            collection_view,
            collection_key,
            subject: record.subject,
            passive: false,
            outcome: PropagationOutcome::default(),
            detail,
        })
    }

    /// Decode a [`UIEvent`] from one `EngineEventQueue` UI payload buffer
    /// (`[UIEventRecord bytes][local arena bytes]`).
    #[doc(hidden)]
    pub fn from_wire_bytes(canvas: Entity, bytes: &[u8], frame: u64, sequence: u64) -> Result<Self, AbiDecodeError> {
        const RECORD_BYTES: usize = <UIEventRecord as AbiType>::ABI_SIZE as usize;
        if bytes.len() < RECORD_BYTES {
            return Err(AbiDecodeError::Truncated {
                record: <UIEventRecord as AbiType>::ABI_NAME,
                needed: <UIEventRecord as AbiType>::ABI_SIZE,
                available: bytes.len() as u32,
            });
        }
        let mut record = UIEventRecord::abi_read(&bytes[..RECORD_BYTES])?;
        record.frame = frame;
        record.sequence = sequence;
        Self::from_wire(canvas, &record, &bytes[RECORD_BYTES..])
    }
}

fn decode_detail(record: &UIEventRecord, arena: &[u8]) -> Result<UIEventDetail, AbiDecodeError> {
    match record.payload.data()? {
        UIActionPayloadData::None => Ok(UIEventDetail::None),
        UIActionPayloadData::Pointer(facts) => Ok(UIEventDetail::Pointer(PointerEvent {
            pointer_id: facts.pointer,
            pointer_type: facts.pointer_type,
            button: facts.button,
            buttons: facts.buttons,
            client_x: facts.window_x,
            client_y: facts.window_y,
            movement_x: facts.delta_x,
            movement_y: facts.delta_y,
            pressure: facts.pressure.get(),
            click_count: facts.click_count,
        })),
        UIActionPayloadData::Scroll(scroll) => Ok(UIEventDetail::Scroll([scroll.delta_x, scroll.delta_y])),
        UIActionPayloadData::Focus(related) => Ok(UIEventDetail::Focus(FocusEvent {
            related_target: wire_optional_entity(related),
        })),
        UIActionPayloadData::Value(value) => {
            let value = UIValue::from_wire(value, arena)?;
            if record.event == UIEventId::Key {
                let key = match value {
                    UIValue::Text(text) => text,
                    _ => String::new(),
                };
                Ok(UIEventDetail::Keyboard(KeyboardEvent {
                    key,
                    shift_key: record.modifiers.contains(UIActionModifiers::SHIFT),
                    ctrl_key: record.modifiers.contains(UIActionModifiers::CONTROL),
                    alt_key: record.modifiers.contains(UIActionModifiers::ALT),
                    meta_key: record.modifiers.contains(UIActionModifiers::META),
                }))
            } else {
                Ok(UIEventDetail::Input(InputEvent {
                    property: UIPropertyId::new(record.subject),
                    value,
                }))
            }
        }
        UIActionPayloadData::Command(command) => {
            let argument = match command.argument.get() {
                Some(value) => Some(UIValue::from_wire(value, arena)?),
                None => None,
            };
            Ok(UIEventDetail::Command(CommandEvent {
                command: command.action,
                argument,
            }))
        }
        UIActionPayloadData::Drag(drag) => Ok(UIEventDetail::Drag(DragEvent {
            source: u64_to_entity(drag.source),
            drop_target: wire_optional_entity(drag.target),
            client_x: drag.facts.window_x,
            client_y: drag.facts.window_y,
            value: UIValue::from_wire(drag.value, arena)?,
        })),
        UIActionPayloadData::Popup(popup) => Ok(UIEventDetail::Toggle(ToggleEvent {
            popup: u64_to_entity(popup.popup),
            is_open: record.phase == UIEventPhase::Start,
            reason: popup.reason,
        })),
        UIActionPayloadData::Wheel(wheel) => Ok(UIEventDetail::Wheel(WheelEvent {
            delta_x: wheel.delta_x,
            delta_y: wheel.delta_y,
            delta_mode: wheel.delta_mode,
            client_x: wheel.facts.window_x,
            client_y: wheel.facts.window_y,
        })),
    }
}

fn wire_optional_entity(bits: u64) -> Option<Entity> {
    (bits != 0).then(|| u64_to_entity(bits))
}

pub(crate) fn read_arena_str(arena: &[u8], text: UIStringRef) -> Result<&str, AbiDecodeError> {
    if text.is_empty() {
        return Ok("");
    }
    let start = text.offset as usize;
    let end = start
        .checked_add(text.byte_len as usize)
        .ok_or(AbiDecodeError::ArenaOutOfBounds {
            what: "text",
            offset: text.offset,
            len: text.byte_len,
        })?;
    let bytes = arena.get(start..end).ok_or(AbiDecodeError::ArenaOutOfBounds {
        what: "text",
        offset: text.offset,
        len: text.byte_len,
    })?;
    core::str::from_utf8(bytes).map_err(|_| AbiDecodeError::InvalidUtf8 { what: "text" })
}

#[cfg(test)]
#[path = "tests/web_event.rs"]
mod tests;
