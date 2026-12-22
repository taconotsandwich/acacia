//! Owned payload shapes carried by internal UI event producers.

use crate::ids::UIActionId;
use crate::input::{UIPointerFacts, UIWheelDeltaMode};
use crate::navigation::UIPopupReason;
use crate::value::UIValue;

/// Scroll movement carried by scroll events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIActionScroll {
    pub delta_x: f32,
    pub delta_y: f32,
}

/// Semantic command carried by command and submit events.
#[derive(Clone, Debug, PartialEq)]
pub struct UIActionCommand {
    pub action: UIActionId,
    pub argument: Option<UIValue>,
}

/// Drag state carried by drag events.
#[derive(Clone, Debug, PartialEq)]
pub struct UIActionDrag {
    pub source: u64,
    pub target: u64,
    pub facts: UIPointerFacts,
    pub value: UIValue,
}

/// Popup state carried by toggle events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIActionPopup {
    pub popup: u64,
    pub reason: UIPopupReason,
}

/// Wheel movement and pointer coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIActionWheel {
    pub facts: UIPointerFacts,
    pub delta_x: f32,
    pub delta_y: f32,
    pub delta_mode: UIWheelDeltaMode,
}

/// Key carried by key events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIActionKey {
    pub key: String,
    /// Whether the key was already held when it went down.
    pub repeat: bool,
}

ui_enum! {
    /// Discriminant describing which payload shape an event carries.
    pub enum UIActionPayloadKind {
        None = 0,
        Pointer = 2,
        Scroll = 3,
        Focus = 5,
        Value = 6,
        Command = 7,
        Drag = 8,
        Popup = 9,
        Wheel = 10,
        Key = 11,
    }
}

/// Everything one semantic action reports beyond its event key and modifiers.
#[derive(Clone, Debug, PartialEq)]
pub enum UIActionPayloadData {
    None,
    Pointer(UIPointerFacts),
    Scroll(UIActionScroll),
    Focus(u64),
    Value(UIValue),
    Command(UIActionCommand),
    Drag(UIActionDrag),
    Popup(UIActionPopup),
    Wheel(UIActionWheel),
    Key(UIActionKey),
}

/// Owned payload wrapper carried by internal UI event sinks.
#[derive(Clone, Debug, PartialEq)]
pub struct UIActionPayload {
    data: UIActionPayloadData,
}

impl UIActionPayload {
    pub fn new(data: UIActionPayloadData) -> Self {
        Self { data }
    }

    pub const fn kind(&self) -> UIActionPayloadKind {
        match &self.data {
            UIActionPayloadData::None => UIActionPayloadKind::None,
            UIActionPayloadData::Pointer(_) => UIActionPayloadKind::Pointer,
            UIActionPayloadData::Scroll(_) => UIActionPayloadKind::Scroll,
            UIActionPayloadData::Focus(_) => UIActionPayloadKind::Focus,
            UIActionPayloadData::Value(_) => UIActionPayloadKind::Value,
            UIActionPayloadData::Command(_) => UIActionPayloadKind::Command,
            UIActionPayloadData::Drag(_) => UIActionPayloadKind::Drag,
            UIActionPayloadData::Popup(_) => UIActionPayloadKind::Popup,
            UIActionPayloadData::Wheel(_) => UIActionPayloadKind::Wheel,
            UIActionPayloadData::Key(_) => UIActionPayloadKind::Key,
        }
    }

    pub fn data(&self) -> &UIActionPayloadData {
        &self.data
    }

    pub fn into_data(self) -> UIActionPayloadData {
        self.data
    }
}
