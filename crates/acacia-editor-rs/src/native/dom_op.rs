//! Typed DOM operations recorded on the editor session thread and replayed on
//! the host main thread against the mounted ECS UI world.

use acacia_ui_api::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord, UIDrawKind,
    UIFillRule, UIScrollAlignment, UITextRange, UIValue,
};

/// Serialized `<canvas>` draw list item recorded across the editor session
/// boundary.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EditorDrawItem {
    pub kind: UIDrawKind,
    pub fill_rule: UIFillRule,
    pub bounds: [f32; 4],
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    pub stroke_width: f32,
    pub font_size: f32,
    pub data: String,
}

/// One typed DOM write recorded by Rust or C# editor code on the session thread
/// and applied on the main thread before UI layout.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum EditorDomOp {
    ClearFocus {
        canvas: u64,
    },
    SetTextContent {
        canvas: u64,
        element: u64,
        text: String,
    },
    SetAttribute {
        canvas: u64,
        element: u64,
        name: String,
        value: String,
    },
    RemoveAttribute {
        canvas: u64,
        element: u64,
        name: String,
    },
    SetClass {
        canvas: u64,
        element: u64,
        token: String,
        enabled: bool,
    },
    ReplaceClass {
        canvas: u64,
        element: u64,
        old_token: String,
        new_token: String,
    },
    SetStyleProperty {
        canvas: u64,
        element: u64,
        property: String,
        value: String,
    },
    RemoveStyleProperty {
        canvas: u64,
        element: u64,
        property: String,
    },
    SetHidden {
        canvas: u64,
        element: u64,
        value: bool,
    },
    SetEnabled {
        canvas: u64,
        element: u64,
        value: bool,
    },
    SetValue {
        canvas: u64,
        element: u64,
        value: String,
    },
    SetNumber {
        canvas: u64,
        element: u64,
        value: f64,
    },
    SetValueAsNumber {
        canvas: u64,
        element: u64,
        value: Option<f64>,
    },
    SetChecked {
        canvas: u64,
        element: u64,
        value: bool,
    },
    SetReadOnly {
        canvas: u64,
        element: u64,
        value: bool,
    },
    SetInputMode {
        canvas: u64,
        element: u64,
        value: String,
    },
    SetExpanded {
        canvas: u64,
        element: u64,
        value: bool,
    },
    SetSelectedIndex {
        canvas: u64,
        element: u64,
        index: Option<i64>,
    },
    SetSelectedKey {
        canvas: u64,
        element: u64,
        key: Option<UICollectionKey>,
    },
    SetSelectedKeys {
        canvas: u64,
        element: u64,
        keys: Vec<UICollectionKey>,
    },
    SetTextSelection {
        canvas: u64,
        element: u64,
        anchor: u32,
        focus: u32,
    },
    ReplaceSelection {
        canvas: u64,
        element: u64,
        text: String,
    },
    SetTextRanges {
        canvas: u64,
        element: u64,
        ranges: Vec<UITextRange>,
    },
    SetTreeExpanded {
        canvas: u64,
        element: u64,
        key: UICollectionKey,
        expanded: bool,
    },
    SetState {
        canvas: u64,
        element: u64,
        name: String,
        enabled: bool,
    },
    SetScrollOffset {
        canvas: u64,
        element: u64,
        offset: [f32; 2],
    },
    Focus {
        canvas: u64,
        element: u64,
    },
    Blur {
        canvas: u64,
        element: u64,
    },
    ShowModal {
        canvas: u64,
        element: u64,
    },
    Close {
        canvas: u64,
        element: u64,
    },
    ShowPopover {
        canvas: u64,
        element: u64,
    },
    TogglePopover {
        canvas: u64,
        element: u64,
        force: Option<bool>,
    },
    ScrollIntoView {
        canvas: u64,
        element: u64,
        block: UIScrollAlignment,
        inline: UIScrollAlignment,
    },
    SetBinding {
        canvas: u64,
        binding: UIBindingId,
        value: UIValue,
    },
    ApplyBindings {
        canvas: u64,
        writes: Vec<UIBindingWrite>,
    },
    ReplaceCollection {
        canvas: u64,
        collection: UICollectionId,
        records: Vec<UICollectionRecord>,
    },
    ApplyCollectionDiff {
        canvas: u64,
        collection: UICollectionId,
        changes: Vec<UICollectionChange>,
    },
    ReplaceDrawList {
        canvas: u64,
        element: u64,
        items: Vec<EditorDrawItem>,
    },
    SetRenderTexture {
        canvas: u64,
        element: u64,
        texture: Option<u64>,
    },
    SetTexture {
        canvas: u64,
        element: u64,
        texture: Option<u64>,
    },
}
