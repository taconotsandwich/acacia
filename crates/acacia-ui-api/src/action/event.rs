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
}

const fn row(id: UiEventId, phase: UiEventPhase, payload: UiActionPayloadKind) -> UiEventRow {
    UiEventRow { id, phase, payload }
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
        acacia_events::EventPayloadKind::UiMount => Some(UiActionPayloadKind::Mount),
        acacia_events::EventPayloadKind::UiPointer => Some(UiActionPayloadKind::Pointer),
        acacia_events::EventPayloadKind::UiScroll => Some(UiActionPayloadKind::Scroll),
        acacia_events::EventPayloadKind::UiPinch => Some(UiActionPayloadKind::Pinch),
        acacia_events::EventPayloadKind::UiFocus => Some(UiActionPayloadKind::Focus),
        acacia_events::EventPayloadKind::UiValue => Some(UiActionPayloadKind::Value),
        acacia_events::EventPayloadKind::UiCommand => Some(UiActionPayloadKind::Command),
        acacia_events::EventPayloadKind::UiDrag => Some(UiActionPayloadKind::Drag),
        acacia_events::EventPayloadKind::UiPopup => Some(UiActionPayloadKind::Popup),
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
    /// The change of `property`.
    pub const fn change(property: UiPropertyId) -> Self {
        Self {
            id: UiEventId::Change,
            phase: UiEventPhase::End,
            subject: property.get(),
        }
    }

    /// `phase` of a transition of `property`.
    pub const fn transition(property: UiPropertyId, phase: UiEventPhase) -> Self {
        Self {
            id: UiEventId::Transition,
            phase,
            subject: property.get(),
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
    /// This event's bit in a set of events, such as the set an element asks
    /// to hear from the elements below it.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }

    /// This event at `phase`, naming nothing.
    pub const fn at(self, phase: UiEventPhase) -> UiEventKey {
        UiEventKey {
            id: self,
            phase,
            subject: 0,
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
