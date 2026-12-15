//! What a semantic action is about, which stage of it a record reports, and
//! the one payload shape each such pair carries.
//!
//! An action's identity is a number looked up in a table rather than a variant
//! of the payload union. Publishing something new adds an identifier or a row
//! here; no record changes its layout for it.

use super::payload::UIActionPayloadKind;
use crate::ids::UIPropertyId;

crate::abi_enum! {
    /// What a semantic action is about.
    ///
    /// An identifier is permanent: it is never renumbered and never reused.
    pub enum UIEventId {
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
    pub enum UIEventPhase {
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
    pub enum UIDispatchPhase {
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
pub struct UIEventRow {
    /// What the action is about.
    pub id: UIEventId,
    /// Which stage of it the row describes.
    pub phase: UIEventPhase,
    /// The one payload shape the pair carries.
    pub payload: UIActionPayloadKind,
    /// Whether the action propagates from its target to its ancestors.
    pub bubbles: bool,
    /// Whether the event is composed according to its DOM event type.
    pub composed: bool,
    /// Whether a listener can cancel what the event would go on to do, as
    /// its DOM event type can (DOM §2.10, the canceled flag).
    pub cancelable: bool,
}

const fn row(id: UIEventId, phase: UIEventPhase, payload: UIActionPayloadKind) -> UIEventRow {
    use UIEventId as Id;
    use UIEventPhase as Phase;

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
    UIEventRow {
        id,
        phase,
        payload,
        bubbles,
        composed,
        cancelable,
    }
}

const fn ui_event_id_from_offset(offset: u8) -> Option<UIEventId> {
    match offset {
        0 => Some(UIEventId::Mount),
        1 => Some(UIEventId::Hover),
        2 => Some(UIEventId::Press),
        3 => Some(UIEventId::Click),
        4 => Some(UIEventId::Scroll),
        5 => Some(UIEventId::Pan),
        6 => Some(UIEventId::Pinch),
        7 => Some(UIEventId::Focus),
        8 => Some(UIEventId::Change),
        9 => Some(UIEventId::Command),
        10 => Some(UIEventId::Submit),
        11 => Some(UIEventId::Drag),
        12 => Some(UIEventId::DragOver),
        13 => Some(UIEventId::Popup),
        14 => Some(UIEventId::Key),
        15 => Some(UIEventId::Transition),
        16 => Some(UIEventId::Animation),
        17 => Some(UIEventId::Layout),
        18 => Some(UIEventId::Load),
        19 => Some(UIEventId::Input),
        20 => Some(UIEventId::DoubleClick),
        21 => Some(UIEventId::ContextMenu),
        22 => Some(UIEventId::Wheel),
        23 => Some(UIEventId::FocusIn),
        24 => Some(UIEventId::FocusOut),
        25 => Some(UIEventId::Reset),
        _ => None,
    }
}

const fn ui_phase_from_engine(phase: acacia_events::EventPhase) -> UIEventPhase {
    match phase {
        acacia_events::EventPhase::Start => UIEventPhase::Start,
        acacia_events::EventPhase::Update => UIEventPhase::Update,
        acacia_events::EventPhase::End => UIEventPhase::End,
        acacia_events::EventPhase::Cancel => UIEventPhase::Cancel,
    }
}

const fn ui_payload_from_engine(kind: acacia_events::EventPayloadKind) -> Option<UIActionPayloadKind> {
    match kind {
        acacia_events::EventPayloadKind::None => Some(UIActionPayloadKind::None),
        acacia_events::EventPayloadKind::UIMount => Some(UIActionPayloadKind::Mount),
        acacia_events::EventPayloadKind::UIPointer => Some(UIActionPayloadKind::Pointer),
        acacia_events::EventPayloadKind::UIScroll => Some(UIActionPayloadKind::Scroll),
        acacia_events::EventPayloadKind::UIPinch => Some(UIActionPayloadKind::Pinch),
        acacia_events::EventPayloadKind::UIFocus => Some(UIActionPayloadKind::Focus),
        acacia_events::EventPayloadKind::UIValue => Some(UIActionPayloadKind::Value),
        acacia_events::EventPayloadKind::UICommand => Some(UIActionPayloadKind::Command),
        acacia_events::EventPayloadKind::UIDrag => Some(UIActionPayloadKind::Drag),
        acacia_events::EventPayloadKind::UIPopup => Some(UIActionPayloadKind::Popup),
        acacia_events::EventPayloadKind::UIWheel => Some(UIActionPayloadKind::Wheel),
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
const UI_EVENT_ROWS: [UIEventRow; UI_ROW_COUNT] = {
    let placeholder = row(UIEventId::Mount, UIEventPhase::Start, UIActionPayloadKind::None);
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
pub const UI_EVENT_TABLE: &[UIEventRow] = &UI_EVENT_ROWS;

/// One web event name and the `(event, phase)` pair it matches in `acacia-on`
/// and `acacia-on-stop`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIEventNameRow {
    /// Authored web event name.
    pub name: &'static str,
    /// Event identifier the name matches.
    pub id: UIEventId,
    /// Event phase the name matches.
    pub phase: UIEventPhase,
}

const fn name_row(name: &'static str, id: UIEventId, phase: UIEventPhase) -> UIEventNameRow {
    UIEventNameRow { name, id, phase }
}

/// Explicit mapping from authored web event names to published `(event, phase)`
/// pairs, covering every row of [`UI_EVENT_TABLE`].
pub const UI_EVENT_NAMES: &[UIEventNameRow] = &[
    name_row("mount", UIEventId::Mount, UIEventPhase::Start),
    name_row("mount", UIEventId::Mount, UIEventPhase::End),
    name_row("pointerenter", UIEventId::Hover, UIEventPhase::Start),
    name_row("pointermove", UIEventId::Hover, UIEventPhase::Update),
    name_row("pointerleave", UIEventId::Hover, UIEventPhase::End),
    name_row("pointerdown", UIEventId::Press, UIEventPhase::Start),
    name_row("pointerup", UIEventId::Press, UIEventPhase::End),
    name_row("pointercancel", UIEventId::Press, UIEventPhase::Cancel),
    name_row("click", UIEventId::Click, UIEventPhase::End),
    name_row("scroll", UIEventId::Scroll, UIEventPhase::Update),
    name_row("scrollend", UIEventId::Scroll, UIEventPhase::End),
    name_row("pan", UIEventId::Pan, UIEventPhase::Start),
    name_row("pan", UIEventId::Pan, UIEventPhase::Update),
    name_row("pan", UIEventId::Pan, UIEventPhase::End),
    name_row("pan", UIEventId::Pan, UIEventPhase::Cancel),
    name_row("pinch", UIEventId::Pinch, UIEventPhase::Start),
    name_row("pinch", UIEventId::Pinch, UIEventPhase::Update),
    name_row("pinch", UIEventId::Pinch, UIEventPhase::End),
    name_row("pinch", UIEventId::Pinch, UIEventPhase::Cancel),
    name_row("focus", UIEventId::Focus, UIEventPhase::Start),
    name_row("blur", UIEventId::Focus, UIEventPhase::End),
    name_row("change", UIEventId::Change, UIEventPhase::End),
    name_row("command", UIEventId::Command, UIEventPhase::End),
    name_row("submit", UIEventId::Submit, UIEventPhase::End),
    name_row("cancel", UIEventId::Submit, UIEventPhase::Cancel),
    name_row("cancel", UIEventId::Input, UIEventPhase::Cancel),
    name_row("dragstart", UIEventId::Drag, UIEventPhase::Start),
    name_row("drag", UIEventId::Drag, UIEventPhase::Update),
    name_row("dragend", UIEventId::Drag, UIEventPhase::End),
    name_row("dragend", UIEventId::Drag, UIEventPhase::Cancel),
    name_row("dragenter", UIEventId::DragOver, UIEventPhase::Start),
    name_row("dragover", UIEventId::DragOver, UIEventPhase::Update),
    name_row("drop", UIEventId::DragOver, UIEventPhase::End),
    name_row("dragleave", UIEventId::DragOver, UIEventPhase::Cancel),
    name_row("toggle", UIEventId::Popup, UIEventPhase::Start),
    name_row("toggle", UIEventId::Popup, UIEventPhase::End),
    name_row("keydown", UIEventId::Key, UIEventPhase::Start),
    name_row("keyup", UIEventId::Key, UIEventPhase::End),
    name_row("keyup", UIEventId::Key, UIEventPhase::Cancel),
    name_row("transitionstart", UIEventId::Transition, UIEventPhase::Start),
    name_row("transitionend", UIEventId::Transition, UIEventPhase::End),
    name_row("transitioncancel", UIEventId::Transition, UIEventPhase::Cancel),
    name_row("animationstart", UIEventId::Animation, UIEventPhase::Start),
    name_row("animationiteration", UIEventId::Animation, UIEventPhase::Update),
    name_row("animationend", UIEventId::Animation, UIEventPhase::End),
    name_row("animationcancel", UIEventId::Animation, UIEventPhase::Cancel),
    name_row("layout", UIEventId::Layout, UIEventPhase::End),
    name_row("input", UIEventId::Input, UIEventPhase::End),
    name_row("dblclick", UIEventId::DoubleClick, UIEventPhase::End),
    name_row("contextmenu", UIEventId::ContextMenu, UIEventPhase::End),
    name_row("wheel", UIEventId::Wheel, UIEventPhase::End),
    name_row("focusin", UIEventId::FocusIn, UIEventPhase::End),
    name_row("focusout", UIEventId::FocusOut, UIEventPhase::End),
    name_row("reset", UIEventId::Reset, UIEventPhase::End),
];

/// A set of `(UIEventId, UIEventPhase)` pairs, with bit `id * 4 + phase`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UIEventSet(u128);

impl UIEventSet {
    /// An empty set matching no event or phase.
    pub const EMPTY: Self = Self(0);

    /// The single bit for `(id, phase)` at `id as u32 * 4 + phase as u32`.
    pub const fn of(id: UIEventId, phase: UIEventPhase) -> Self {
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
    pub const fn contains(self, id: UIEventId, phase: UIEventPhase) -> bool {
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

    const fn bit_index(id: UIEventId, phase: UIEventPhase) -> u32 {
        (id as u32) * 4 + (phase as u32)
    }
}

impl core::ops::BitOr for UIEventSet {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl core::ops::BitOrAssign for UIEventSet {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

const _: () = {
    assert!((UIEventId::Reset as u32) * 4 + (UIEventPhase::Cancel as u32) < 128);
};

/// What one action reports: an event, the stage of it, and what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIEventKey {
    /// What the action is about.
    pub id: UIEventId,
    /// Which stage of the event the action reports.
    pub phase: UIEventPhase,
    /// What the event names, or zero when it names nothing.
    pub subject: u32,
}

impl UIEventKey {
    /// The live edit of a property.
    pub const fn input(property: UIPropertyId) -> Self {
        Self {
            id: UIEventId::Input,
            phase: UIEventPhase::End,
            subject: property.value(),
        }
    }

    /// The change of a property.
    pub const fn change(property: UIPropertyId) -> Self {
        Self {
            id: UIEventId::Change,
            phase: UIEventPhase::End,
            subject: property.value(),
        }
    }

    /// `phase` of a transition of `property`.
    pub const fn transition(property: UIPropertyId, phase: UIEventPhase) -> Self {
        Self {
            id: UIEventId::Transition,
            phase,
            subject: property.value(),
        }
    }

    /// `phase` of a run of the `@keyframes` rule `name`.
    ///
    /// The subject is the identifier the name derives, the same number every
    /// language surface derives an authored name to, so a listener names the
    /// animation it waits for without asking a running engine.
    pub const fn animation(name: &str, phase: UIEventPhase) -> Self {
        Self {
            id: UIEventId::Animation,
            phase,
            subject: crate::ids::derived_id(name),
        }
    }

    /// `phase` of the key named `name`.
    pub const fn key(name: &str, phase: UIEventPhase) -> Self {
        Self {
            id: UIEventId::Key,
            phase,
            subject: crate::ids::derived_id(name),
        }
    }
}

impl UIEventId {
    /// This event at `phase`, naming nothing.
    pub const fn at(self, phase: UIEventPhase) -> UIEventKey {
        UIEventKey {
            id: self,
            phase,
            subject: 0,
        }
    }

    /// Whether the published event at this phase bubbles.
    pub const fn bubbles(self, phase: UIEventPhase) -> bool {
        match self.payload_kind(phase) {
            Some(payload) => row(self, phase, payload).bubbles,
            None => false,
        }
    }

    /// Whether the published event at this phase is composed.
    pub const fn composed(self, phase: UIEventPhase) -> bool {
        match self.payload_kind(phase) {
            Some(payload) => row(self, phase, payload).composed,
            None => false,
        }
    }

    /// Whether a listener can cancel the published event at this phase:
    /// `click`, `submit`, `reset`, `command`, `keydown` and `keyup`.
    pub const fn cancelable(self, phase: UIEventPhase) -> bool {
        match self.payload_kind(phase) {
            Some(payload) => row(self, phase, payload).cancelable,
            None => false,
        }
    }

    /// The payload shape this event carries at `phase`, when the pair is
    /// published at all.
    pub const fn payload_kind(self, phase: UIEventPhase) -> Option<UIActionPayloadKind> {
        let engine_phase = match phase {
            UIEventPhase::Start => acacia_events::EventPhase::Start,
            UIEventPhase::Update => acacia_events::EventPhase::Update,
            UIEventPhase::End => acacia_events::EventPhase::End,
            UIEventPhase::Cancel => acacia_events::EventPhase::Cancel,
        };
        let id = acacia_events::EventId(acacia_events::EventBlock::UI + self as u16);
        match acacia_events::lookup_event_row(id, engine_phase) {
            Some(row) => ui_payload_from_engine(row.payload),
            None => None,
        }
    }
}
