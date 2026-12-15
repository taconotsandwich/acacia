//! What a semantic action is about, which stage of it a record reports, and
//! the one payload shape each such pair carries.
//!
//! An action's identity is a number looked up in a table rather than a variant
//! of the payload union. Publishing something new adds an identifier or a row
//! here; no record changes its layout for it.

use super::payload::UiActionPayloadKind;
use crate::ids::UiPropertyId;

crate::abi_enum! {
    /// What a semantic action is about.
    ///
    /// An identifier is permanent: it is never renumbered and never reused.
    pub enum UiEventId {
        /// The element entered or left the mounted tree.
        Mount = 0,
        /// A pointer is over the element.
        Hover = 1,
        /// A pointer button is held on the element.
        Press = 2,
        /// A pointer completed a click or a tap; the pointer type says which.
        Click = 3,
        /// A box scrolled: each movement is an `Update`, and the box says it
        /// came to rest with one `End` once nothing moves or holds it.
        Scroll = 4,
        /// A pan gesture.
        Pan = 5,
        /// A pinch gesture.
        Pinch = 6,
        /// Focus arrived at or left the element.
        Focus = 7,
        /// A property of the element changed; the subject names the property.
        Change = 8,
        /// An authored semantic command fired.
        Command = 9,
        /// The element submitted or cancelled.
        Submit = 10,
        /// A drag, reported to the element it started from.
        Drag = 11,
        /// A drag, reported to the element it is over.
        DragOver = 12,
        /// A popup owned by the element opened or closed.
        Popup = 13,
        /// A key went down, went up, or was cancelled.
        Key = 14,
        /// A style transition ran; the subject names the property.
        Transition = 15,
        /// A keyframe animation ran; the subject names the keyframes.
        Animation = 16,
        /// The element's layout was resolved.
        Layout = 17,
        /// A resource the element shows finished loading. Reserved: no row
        /// publishes it yet.
        Load = 18,
        /// The user edited a control value; `Cancel` reports a pick the user
        /// dismissed without changing it.
        Input = 19,
        /// A pointer completed a double-click.
        DoubleClick = 20,
        /// The user invoked a context menu.
        ContextMenu = 21,
        /// A wheel or trackpad moved.
        Wheel = 22,
        /// Focus arrived at an element and bubbles.
        FocusIn = 23,
        /// Focus left an element and bubbles.
        FocusOut = 24,
        /// A form is about to be reset (HTML §4.10.21.4).
        Reset = 25,
    }
}

crate::abi_enum! {
    /// Which stage of an event a record reports.
    ///
    /// These four are the whole set. An event that happens at one instant
    /// publishes `End` alone.
    pub enum UiEventPhase {
        /// The event began.
        Start = 0,
        /// The event continued.
        Update = 1,
        /// The event completed.
        End = 2,
        /// The event was abandoned before it completed.
        Cancel = 3,
    }
}

crate::abi_enum! {
    /// Which part of DOM dispatch delivered an action.
    pub enum UiDispatchPhase {
        /// An ancestor received the action on the way to its target.
        Capture = 0,
        /// The target received the action.
        Target = 1,
        /// An ancestor received the action on the way back from its target.
        Bubble = 2,
    }
}

/// One row of the event table: a pair the UI publishes and the payload shape
/// that pair carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiEventRow {
    /// What the action is about.
    pub id: UiEventId,
    /// Which stage of it the row describes.
    pub phase: UiEventPhase,
    /// The one payload shape the pair carries.
    pub payload: UiActionPayloadKind,
    /// Whether the action propagates from its target to its ancestors.
    pub bubbles: bool,
    /// Whether the event is composed according to its DOM event type.
    pub composed: bool,
    /// Whether a listener can cancel what the event would go on to do, as
    /// its DOM event type can (DOM §2.10, the canceled flag).
    pub cancelable: bool,
}

const fn row(id: UiEventId, phase: UiEventPhase, payload: UiActionPayloadKind) -> UiEventRow {
    use UiEventId as Id;
    use UiEventPhase as Phase;

    let bubbles = !matches!(
        (id, phase),
        (Id::Mount | Id::Scroll | Id::Focus | Id::Popup | Id::Layout, _)
            | (Id::Hover, Phase::Start | Phase::End)
            | (Id::Submit, Phase::Cancel)
    );
    let composed = !matches!(
        (id, phase),
        (
            Id::Mount | Id::Scroll | Id::Change | Id::Submit | Id::Reset | Id::Popup | Id::Layout,
            _
        ) | (Id::Hover, Phase::Start | Phase::End)
            | (Id::Input, Phase::Cancel)
    );
    let cancelable = matches!(
        (id, phase),
        (Id::Click | Id::Submit | Id::Reset | Id::Command, Phase::End) | (Id::Key, Phase::Start | Phase::End)
    );
    UiEventRow {
        id,
        phase,
        payload,
        bubbles,
        composed,
        cancelable,
    }
}

const fn ui_event_id_from_offset(offset: u8) -> Option<UiEventId> {
    match offset {
        0 => Some(UiEventId::Mount),
        1 => Some(UiEventId::Hover),
        2 => Some(UiEventId::Press),
        3 => Some(UiEventId::Click),
        4 => Some(UiEventId::Scroll),
        5 => Some(UiEventId::Pan),
        6 => Some(UiEventId::Pinch),
        7 => Some(UiEventId::Focus),
        8 => Some(UiEventId::Change),
        9 => Some(UiEventId::Command),
        10 => Some(UiEventId::Submit),
        11 => Some(UiEventId::Drag),
        12 => Some(UiEventId::DragOver),
        13 => Some(UiEventId::Popup),
        14 => Some(UiEventId::Key),
        15 => Some(UiEventId::Transition),
        16 => Some(UiEventId::Animation),
        17 => Some(UiEventId::Layout),
        18 => Some(UiEventId::Load),
        19 => Some(UiEventId::Input),
        20 => Some(UiEventId::DoubleClick),
        21 => Some(UiEventId::ContextMenu),
        22 => Some(UiEventId::Wheel),
        23 => Some(UiEventId::FocusIn),
        24 => Some(UiEventId::FocusOut),
        25 => Some(UiEventId::Reset),
        _ => None,
    }
}

const fn ui_phase_from_engine(phase: acacia_events::EventPhase) -> UiEventPhase {
    match phase {
        acacia_events::EventPhase::Start => UiEventPhase::Start,
        acacia_events::EventPhase::Update => UiEventPhase::Update,
        acacia_events::EventPhase::End => UiEventPhase::End,
        acacia_events::EventPhase::Cancel => UiEventPhase::Cancel,
    }
}

const fn ui_payload_from_engine(kind: acacia_events::EventPayloadKind) -> Option<UiActionPayloadKind> {
    match kind {
        acacia_events::EventPayloadKind::None => Some(UiActionPayloadKind::None),
        acacia_events::EventPayloadKind::UIMount => Some(UiActionPayloadKind::Mount),
        acacia_events::EventPayloadKind::UIPointer => Some(UiActionPayloadKind::Pointer),
        acacia_events::EventPayloadKind::UIScroll => Some(UiActionPayloadKind::Scroll),
        acacia_events::EventPayloadKind::UIPinch => Some(UiActionPayloadKind::Pinch),
        acacia_events::EventPayloadKind::UIFocus => Some(UiActionPayloadKind::Focus),
        acacia_events::EventPayloadKind::UiValue => Some(UiActionPayloadKind::Value),
        acacia_events::EventPayloadKind::UICommand => Some(UiActionPayloadKind::Command),
        acacia_events::EventPayloadKind::UIDrag => Some(UiActionPayloadKind::Drag),
        acacia_events::EventPayloadKind::UIPopup => Some(UiActionPayloadKind::Popup),
        acacia_events::EventPayloadKind::UIWheel => Some(UiActionPayloadKind::Wheel),
        _ => None,
    }
}

const fn count_ui_rows() -> usize {
    let mut count = 0;
    let mut i = 0;
    while i < acacia_events::ENGINE_EVENT_TABLE.len() {
        let entry = acacia_events::ENGINE_EVENT_TABLE[i];
        if acacia_events::EventBlock::base(entry.id) == acacia_events::EventBlock::UI {
            count += 1;
        }
        i += 1;
    }
    count
}

const UI_ROW_COUNT: usize = count_ui_rows();
const UI_EVENT_ROWS: [UiEventRow; UI_ROW_COUNT] = {
    let placeholder = row(UiEventId::Mount, UiEventPhase::Start, UiActionPayloadKind::None);
    let mut rows = [placeholder; UI_ROW_COUNT];
    let mut out = 0;
    let mut i = 0;
    while i < acacia_events::ENGINE_EVENT_TABLE.len() {
        let entry = acacia_events::ENGINE_EVENT_TABLE[i];
        if acacia_events::EventBlock::base(entry.id) == acacia_events::EventBlock::UI {
            let offset = acacia_events::EventBlock::offset(entry.id);
            let id = match ui_event_id_from_offset(offset) {
                Some(id) => id,
                None => panic!("unrecognized UI event offset in ENGINE_EVENT_TABLE"),
            };
            let payload = match ui_payload_from_engine(entry.payload) {
                Some(payload) => payload,
                None => panic!("non-UI payload kind in ENGINE_EVENT_TABLE UI block"),
            };
            rows[out] = row(id, ui_phase_from_engine(entry.phase), payload);
            out += 1;
        }
        i += 1;
    }
    rows
};

/// Every `(event, phase)` pair the UI publishes, projected directly from
/// [`acacia_events::ENGINE_EVENT_TABLE`]'s UI (`0x0500`) domain block.
pub const UI_EVENT_TABLE: &[UiEventRow] = &UI_EVENT_ROWS;

/// One web event name and the `(event, phase)` pair it matches in `acacia-on`
/// and `acacia-on-stop`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiEventNameRow {
    /// Authored web event name.
    pub name: &'static str,
    /// Event identifier the name matches.
    pub id: UiEventId,
    /// Event phase the name matches.
    pub phase: UiEventPhase,
}

const fn name_row(name: &'static str, id: UiEventId, phase: UiEventPhase) -> UiEventNameRow {
    UiEventNameRow { name, id, phase }
}

/// Explicit mapping from authored web event names to published `(event, phase)`
/// pairs, covering every row of [`UI_EVENT_TABLE`].
pub const UI_EVENT_NAMES: &[UiEventNameRow] = &[
    name_row("mount", UiEventId::Mount, UiEventPhase::Start),
    name_row("mount", UiEventId::Mount, UiEventPhase::End),
    name_row("pointerenter", UiEventId::Hover, UiEventPhase::Start),
    name_row("pointermove", UiEventId::Hover, UiEventPhase::Update),
    name_row("pointerleave", UiEventId::Hover, UiEventPhase::End),
    name_row("pointerdown", UiEventId::Press, UiEventPhase::Start),
    name_row("pointerup", UiEventId::Press, UiEventPhase::End),
    name_row("pointercancel", UiEventId::Press, UiEventPhase::Cancel),
    name_row("click", UiEventId::Click, UiEventPhase::End),
    name_row("scroll", UiEventId::Scroll, UiEventPhase::Update),
    name_row("scrollend", UiEventId::Scroll, UiEventPhase::End),
    name_row("pan", UiEventId::Pan, UiEventPhase::Start),
    name_row("pan", UiEventId::Pan, UiEventPhase::Update),
    name_row("pan", UiEventId::Pan, UiEventPhase::End),
    name_row("pan", UiEventId::Pan, UiEventPhase::Cancel),
    name_row("pinch", UiEventId::Pinch, UiEventPhase::Start),
    name_row("pinch", UiEventId::Pinch, UiEventPhase::Update),
    name_row("pinch", UiEventId::Pinch, UiEventPhase::End),
    name_row("pinch", UiEventId::Pinch, UiEventPhase::Cancel),
    name_row("focus", UiEventId::Focus, UiEventPhase::Start),
    name_row("blur", UiEventId::Focus, UiEventPhase::End),
    name_row("change", UiEventId::Change, UiEventPhase::End),
    name_row("command", UiEventId::Command, UiEventPhase::End),
    name_row("submit", UiEventId::Submit, UiEventPhase::End),
    name_row("cancel", UiEventId::Submit, UiEventPhase::Cancel),
    name_row("cancel", UiEventId::Input, UiEventPhase::Cancel),
    name_row("dragstart", UiEventId::Drag, UiEventPhase::Start),
    name_row("drag", UiEventId::Drag, UiEventPhase::Update),
    name_row("dragend", UiEventId::Drag, UiEventPhase::End),
    name_row("dragend", UiEventId::Drag, UiEventPhase::Cancel),
    name_row("dragenter", UiEventId::DragOver, UiEventPhase::Start),
    name_row("dragover", UiEventId::DragOver, UiEventPhase::Update),
    name_row("drop", UiEventId::DragOver, UiEventPhase::End),
    name_row("dragleave", UiEventId::DragOver, UiEventPhase::Cancel),
    name_row("toggle", UiEventId::Popup, UiEventPhase::Start),
    name_row("toggle", UiEventId::Popup, UiEventPhase::End),
    name_row("keydown", UiEventId::Key, UiEventPhase::Start),
    name_row("keyup", UiEventId::Key, UiEventPhase::End),
    name_row("keyup", UiEventId::Key, UiEventPhase::Cancel),
    name_row("transitionstart", UiEventId::Transition, UiEventPhase::Start),
    name_row("transitionend", UiEventId::Transition, UiEventPhase::End),
    name_row("transitioncancel", UiEventId::Transition, UiEventPhase::Cancel),
    name_row("animationstart", UiEventId::Animation, UiEventPhase::Start),
    name_row("animationiteration", UiEventId::Animation, UiEventPhase::Update),
    name_row("animationend", UiEventId::Animation, UiEventPhase::End),
    name_row("animationcancel", UiEventId::Animation, UiEventPhase::Cancel),
    name_row("layout", UiEventId::Layout, UiEventPhase::End),
    name_row("input", UiEventId::Input, UiEventPhase::End),
    name_row("dblclick", UiEventId::DoubleClick, UiEventPhase::End),
    name_row("contextmenu", UiEventId::ContextMenu, UiEventPhase::End),
    name_row("wheel", UiEventId::Wheel, UiEventPhase::End),
    name_row("focusin", UiEventId::FocusIn, UiEventPhase::End),
    name_row("focusout", UiEventId::FocusOut, UiEventPhase::End),
    name_row("reset", UiEventId::Reset, UiEventPhase::End),
];

/// A set of `(UiEventId, UiEventPhase)` pairs, with bit `id * 4 + phase`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UiEventSet(u128);

impl UiEventSet {
    /// An empty set matching no event or phase.
    pub const EMPTY: Self = Self(0);

    /// The single bit for `(id, phase)` at `id as u32 * 4 + phase as u32`.
    pub const fn of(id: UiEventId, phase: UiEventPhase) -> Self {
        Self(1u128 << Self::bit_index(id, phase))
    }

    /// Construct a set from raw bit storage.
    pub const fn from_bits(bits: u128) -> Self {
        Self(bits)
    }

    /// Raw bit storage.
    pub const fn bits(self) -> u128 {
        self.0
    }

    /// Whether the set matches no `(event, phase)` pair.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether `(id, phase)` is in the set.
    pub const fn contains(self, id: UiEventId, phase: UiEventPhase) -> bool {
        (self.0 & (1u128 << Self::bit_index(id, phase))) != 0
    }

    /// Union of two event sets.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether any pair in `other` is also in `self`.
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    const fn bit_index(id: UiEventId, phase: UiEventPhase) -> u32 {
        (id as u32) * 4 + (phase as u32)
    }
}

impl core::ops::BitOr for UiEventSet {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl core::ops::BitOrAssign for UiEventSet {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

const _: () = {
    assert!((UiEventId::Reset as u32) * 4 + (UiEventPhase::Cancel as u32) < 128);
};

/// What one action reports: an event, the stage of it, and what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiEventKey {
    /// What the action is about.
    pub id: UiEventId,
    /// Which stage of the event the action reports.
    pub phase: UiEventPhase,
    /// What the event names, or zero when it names nothing.
    pub subject: u32,
}

impl UiEventKey {
    /// The live edit of a property.
    pub const fn input(property: UiPropertyId) -> Self {
        Self {
            id: UiEventId::Input,
            phase: UiEventPhase::End,
            subject: property.value(),
        }
    }

    /// The change of a property.
    pub const fn change(property: UiPropertyId) -> Self {
        Self {
            id: UiEventId::Change,
            phase: UiEventPhase::End,
            subject: property.value(),
        }
    }

    /// `phase` of a transition of `property`.
    pub const fn transition(property: UiPropertyId, phase: UiEventPhase) -> Self {
        Self {
            id: UiEventId::Transition,
            phase,
            subject: property.value(),
        }
    }

    /// `phase` of a run of the `@keyframes` rule `name`.
    ///
    /// The subject is the identifier the name derives, the same number every
    /// language surface derives an authored name to, so a listener names the
    /// animation it waits for without asking a running engine.
    pub const fn animation(name: &str, phase: UiEventPhase) -> Self {
        Self {
            id: UiEventId::Animation,
            phase,
            subject: crate::ids::derived_id(name),
        }
    }

    /// `phase` of the key named `name`.
    pub const fn key(name: &str, phase: UiEventPhase) -> Self {
        Self {
            id: UiEventId::Key,
            phase,
            subject: crate::ids::derived_id(name),
        }
    }
}

impl UiEventId {
    /// This event at `phase`, naming nothing.
    pub const fn at(self, phase: UiEventPhase) -> UiEventKey {
        UiEventKey {
            id: self,
            phase,
            subject: 0,
        }
    }

    /// Whether the published event at this phase bubbles.
    pub const fn bubbles(self, phase: UiEventPhase) -> bool {
        match self.payload_kind(phase) {
            Some(payload) => row(self, phase, payload).bubbles,
            None => false,
        }
    }

    /// Whether the published event at this phase is composed.
    pub const fn composed(self, phase: UiEventPhase) -> bool {
        match self.payload_kind(phase) {
            Some(payload) => row(self, phase, payload).composed,
            None => false,
        }
    }

    /// Whether a listener can cancel the published event at this phase:
    /// `click`, `submit`, `reset`, `command`, `keydown` and `keyup`.
    pub const fn cancelable(self, phase: UiEventPhase) -> bool {
        match self.payload_kind(phase) {
            Some(payload) => row(self, phase, payload).cancelable,
            None => false,
        }
    }

    /// The payload shape this event carries at `phase`, when the pair is
    /// published at all.
    pub const fn payload_kind(self, phase: UiEventPhase) -> Option<UiActionPayloadKind> {
        let engine_phase = match phase {
            UiEventPhase::Start => acacia_events::EventPhase::Start,
            UiEventPhase::Update => acacia_events::EventPhase::Update,
            UiEventPhase::End => acacia_events::EventPhase::End,
            UiEventPhase::Cancel => acacia_events::EventPhase::Cancel,
        };
        let id = acacia_events::EventId(acacia_events::EventBlock::UI + self as u16);
        match acacia_events::lookup_event_row(id, engine_phase) {
            Some(row) => ui_payload_from_engine(row.payload),
            None => None,
        }
    }
}
