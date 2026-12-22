//! Semantic UI event taxonomy and owned action payloads.

mod event;
mod payload;

pub use event::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UIDispatchPhase, UIEventId, UIEventKey, UIEventNameRow, UIEventPhase, UIEventRow,
    UIEventSet, dom_event_name, dom_event_pairs, is_dom_event_name,
};
pub use payload::{
    UIActionCommand, UIActionDrag, UIActionKey, UIActionPayload, UIActionPayloadData, UIActionPayloadKind,
    UIActionPopup, UIActionScroll, UIActionWheel,
};

#[cfg(test)]
#[path = "tests/action/mod.rs"]
mod tests;
