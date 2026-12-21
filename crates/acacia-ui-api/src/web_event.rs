//! DOM-style UI event types exposed to Rust and C# scripts.

use acacia_core::Entity;
use acacia_events::{PropagationOutcome, u64_to_entity};

use crate::action::{UIActionPayloadData, UIDispatchPhase, UIEventId, UIEventKey, UIEventPhase, dom_event_name};
use crate::ids::{UIActionId, UIPointerId, UIPropertyId};
use crate::input::{UIActionModifiers, UIPointerButton, UIPointerButtons, UIPointerType, UIWheelDeltaMode};
use crate::navigation::UIPopupReason;
use crate::value::{UICollectionKey, UIValue};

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
pub(crate) enum UIEventDetail {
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
    pub(crate) canvas: Entity,
    pub(crate) event_type: String,
    pub(crate) target: Entity,
    pub(crate) current_target: Entity,
    pub(crate) dispatch_phase: UIDispatchPhase,
    pub(crate) bubbles: bool,
    pub(crate) cancelable: bool,
    pub(crate) composed: bool,
    pub(crate) is_trusted: bool,
    pub(crate) frame: u64,
    pub(crate) sequence: u64,
    pub(crate) window: u64,
    pub(crate) modifiers: UIActionModifiers,
    pub(crate) authored_id: String,
    pub(crate) collection_view: Option<Entity>,
    pub(crate) collection_key: Option<UICollectionKey>,
    pub(crate) subject: u32,
    pub(crate) passive: bool,
    pub(crate) outcome: PropagationOutcome,
    pub(crate) detail: UIEventDetail,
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_action(
        canvas: Entity,
        frame: u64,
        sequence: u64,
        window: u64,
        target: Entity,
        current_target: Entity,
        dispatch_phase: UIDispatchPhase,
        key: UIEventKey,
        modifiers: UIActionModifiers,
        authored_id: String,
        collection_view: Option<Entity>,
        collection_key: Option<UICollectionKey>,
        payload: &UIActionPayloadData,
    ) -> Option<Self> {
        let name = dom_event_name(key.id, key.phase)?;
        if key.id.payload_kind(key.phase) != Some(payload_kind(payload)) {
            return None;
        }
        let detail = detail_from_payload(key, modifiers, payload);
        Some(Self {
            canvas,
            event_type: name.to_owned(),
            target,
            current_target,
            dispatch_phase,
            bubbles: key.id.bubbles(key.phase),
            cancelable: key.id.cancelable(key.phase),
            composed: key.id.composed(key.phase),
            is_trusted: true,
            frame,
            sequence,
            window,
            modifiers,
            authored_id,
            collection_view,
            collection_key,
            subject: key.subject,
            passive: false,
            outcome: PropagationOutcome::default(),
            detail,
        })
    }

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
}

fn payload_kind(payload: &UIActionPayloadData) -> crate::UIActionPayloadKind {
    match payload {
        UIActionPayloadData::None => crate::UIActionPayloadKind::None,
        UIActionPayloadData::Pointer(_) => crate::UIActionPayloadKind::Pointer,
        UIActionPayloadData::Scroll(_) => crate::UIActionPayloadKind::Scroll,
        UIActionPayloadData::Focus(_) => crate::UIActionPayloadKind::Focus,
        UIActionPayloadData::Value(_) => crate::UIActionPayloadKind::Value,
        UIActionPayloadData::Command(_) => crate::UIActionPayloadKind::Command,
        UIActionPayloadData::Drag(_) => crate::UIActionPayloadKind::Drag,
        UIActionPayloadData::Popup(_) => crate::UIActionPayloadKind::Popup,
        UIActionPayloadData::Wheel(_) => crate::UIActionPayloadKind::Wheel,
    }
}

fn detail_from_payload(key: UIEventKey, modifiers: UIActionModifiers, payload: &UIActionPayloadData) -> UIEventDetail {
    match payload {
        UIActionPayloadData::None => UIEventDetail::None,
        UIActionPayloadData::Pointer(facts) => UIEventDetail::Pointer(PointerEvent {
            pointer_id: facts.pointer,
            pointer_type: facts.pointer_type,
            button: facts.button,
            buttons: facts.buttons,
            client_x: facts.window_x,
            client_y: facts.window_y,
            movement_x: facts.delta_x,
            movement_y: facts.delta_y,
            pressure: facts.pressure,
            click_count: facts.click_count,
        }),
        UIActionPayloadData::Scroll(scroll) => UIEventDetail::Scroll([scroll.delta_x, scroll.delta_y]),
        UIActionPayloadData::Focus(related) => UIEventDetail::Focus(FocusEvent {
            related_target: (*related != 0).then(|| u64_to_entity(*related)),
        }),
        UIActionPayloadData::Value(value) => {
            if key.id == UIEventId::Key {
                let key_name = match value {
                    UIValue::Text(text) => text.clone(),
                    _ => String::new(),
                };
                UIEventDetail::Keyboard(KeyboardEvent {
                    key: key_name,
                    shift_key: modifiers.contains(UIActionModifiers::SHIFT),
                    ctrl_key: modifiers.contains(UIActionModifiers::CONTROL),
                    alt_key: modifiers.contains(UIActionModifiers::ALT),
                    meta_key: modifiers.contains(UIActionModifiers::META),
                })
            } else {
                UIEventDetail::Input(InputEvent {
                    property: UIPropertyId::new(key.subject),
                    value: value.clone(),
                })
            }
        }
        UIActionPayloadData::Command(command) => UIEventDetail::Command(CommandEvent {
            command: command.action,
            argument: command.argument.clone(),
        }),
        UIActionPayloadData::Drag(drag) => UIEventDetail::Drag(DragEvent {
            source: u64_to_entity(drag.source),
            drop_target: (drag.target != 0).then(|| u64_to_entity(drag.target)),
            client_x: drag.facts.window_x,
            client_y: drag.facts.window_y,
            value: drag.value.clone(),
        }),
        UIActionPayloadData::Popup(popup) => UIEventDetail::Toggle(ToggleEvent {
            popup: u64_to_entity(popup.popup),
            is_open: key.phase == UIEventPhase::Start,
            reason: popup.reason,
        }),
        UIActionPayloadData::Wheel(wheel) => UIEventDetail::Wheel(WheelEvent {
            delta_x: wheel.delta_x,
            delta_y: wheel.delta_y,
            delta_mode: wheel.delta_mode,
            client_x: wheel.facts.window_x,
            client_y: wheel.facts.window_y,
        }),
    }
}

#[cfg(test)]
#[path = "tests/web_event.rs"]
mod tests;
