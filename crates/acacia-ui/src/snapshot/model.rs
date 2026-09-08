use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};
use acacia_ui_core::compiled::CompiledNodeId;
use acacia_ui_style::Declaration;
use serde::{Deserialize, Serialize};

use crate::{MountedSelection, UiBindingValue, UiCollectionRecord, UiSelectionKey};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) enum Address {
    Authored(CompiledNodeId),
    Item {
        view: CompiledNodeId,
        key: UiSelectionKey,
        node: CompiledNodeId,
    },
}

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    pub schema: u32,
    pub document: Vec<u8>,
    pub document_key: Option<String>,
    pub bindings: Vec<Option<UiBindingValue>>,
    pub collections: Vec<(UiCollectionId, Vec<UiCollectionRecord>)>,
    pub projections: Vec<Projection>,
    pub nodes: Vec<Node>,
    pub popups: Vec<Popup>,
    pub focus: Option<Address>,
    pub logical_focus: Option<Address>,
    pub hover: Option<Address>,
    pub focus_visible: bool,
    pub focus_modality: FocusModality,
    pub focus_scopes: Vec<(Address, Option<Address>)>,
    pub fields: Vec<Field>,
    pub opacity: Vec<(Address, f32)>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Projection {
    pub view: CompiledNodeId,
    pub expanded: Vec<UiSelectionKey>,
    pub selection_anchor: Option<UiSelectionKey>,
    pub sort: Option<(UiCollectionFieldId, bool)>,
    pub heights: Vec<(UiSelectionKey, f32)>,
    pub viewport: [f32; 2],
    pub gap: f32,
    pub origin: f32,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Node {
    pub address: Address,
    pub values: Vec<(String, String)>,
    pub text: Option<String>,
    pub classes: Option<Vec<String>>,
    pub custom_states: Vec<String>,
    pub presentation: Vec<Declaration>,
    pub visible: bool,
    pub selection: MountedSelection,
    pub active: Option<UiSelectionKey>,
    pub prefix: String,
    pub typed_at: f64,
    pub pseudo_state: u8,
    pub scroll_offset: [f32; 2],
    pub table_sort: Option<bool>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Popup {
    pub node: Address,
    pub anchor: Anchor,
    pub side: u32,
    pub alignment: u32,
    pub offset: f32,
    pub offset_unit: u32,
    pub modal: bool,
    pub dismiss_on_click_away: bool,
    pub dismiss_on_escape: bool,
    pub owner: Option<Address>,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Anchor {
    Element(Address),
    Point([f32; 2]),
}

#[derive(Serialize, Deserialize)]
pub(super) enum FocusModality {
    Pointer,
    Keyboard,
    Programmatic,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Field {
    pub address: Address,
    pub anchor: usize,
    pub caret: usize,
    pub upstream: bool,
    pub composition: Option<(String, Option<(usize, usize)>)>,
}
