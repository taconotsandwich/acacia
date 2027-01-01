//! Typed DOM operations recorded on the editor session thread and replayed on
//! the host main thread against the mounted ECS UI world.

use acacia_ui_api::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord, UIDrawKind,
    UIFillRule, UIScrollAlignment, UITextRange, UIValue,
};

/// What the text positions of an operation count: the host holds the text, so
/// it is the host that turns them into bytes.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EditorTextUnit {
    /// Bytes of the UTF-8 text, as Rust counts.
    Utf8,
    /// UTF-16 code units, as C# counts.
    Utf16,
}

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

/// A UI element image recorded across the editor session boundary: a sprite
/// asset, a texture by its kind and its asset id or handle bits, or RGBA8
/// sRGB straight-alpha pixels (top-to-bottom tightly packed rows).
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum EditorElementImage {
    Nil,
    Asset { id: acacia_core::AssetId },
    RenderAsset { id: acacia_core::AssetId },
    Runtime { handle: u64 },
    Render { handle: u64 },
    Sprite { id: acacia_core::AssetId },
    Rgba8 { width: u32, height: u32, pixels: Vec<u8> },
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
        unit: EditorTextUnit,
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
        unit: EditorTextUnit,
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
    SetImage {
        canvas: u64,
        element: u64,
        image: EditorElementImage,
    },
}

impl EditorDomOp {
    /// Wire bits of the canvas this writes to, zero for the one that holds
    /// [`Self::element`].
    pub fn canvas(&self) -> u64 {
        match self {
            Self::ClearFocus { canvas }
            | Self::SetTextContent { canvas, .. }
            | Self::SetAttribute { canvas, .. }
            | Self::RemoveAttribute { canvas, .. }
            | Self::SetClass { canvas, .. }
            | Self::ReplaceClass { canvas, .. }
            | Self::SetStyleProperty { canvas, .. }
            | Self::RemoveStyleProperty { canvas, .. }
            | Self::SetHidden { canvas, .. }
            | Self::SetEnabled { canvas, .. }
            | Self::SetValue { canvas, .. }
            | Self::SetNumber { canvas, .. }
            | Self::SetValueAsNumber { canvas, .. }
            | Self::SetChecked { canvas, .. }
            | Self::SetReadOnly { canvas, .. }
            | Self::SetInputMode { canvas, .. }
            | Self::SetExpanded { canvas, .. }
            | Self::SetSelectedIndex { canvas, .. }
            | Self::SetSelectedKey { canvas, .. }
            | Self::SetSelectedKeys { canvas, .. }
            | Self::SetTextSelection { canvas, .. }
            | Self::ReplaceSelection { canvas, .. }
            | Self::SetTextRanges { canvas, .. }
            | Self::SetTreeExpanded { canvas, .. }
            | Self::SetState { canvas, .. }
            | Self::SetScrollOffset { canvas, .. }
            | Self::Focus { canvas, .. }
            | Self::Blur { canvas, .. }
            | Self::ShowModal { canvas, .. }
            | Self::Close { canvas, .. }
            | Self::ShowPopover { canvas, .. }
            | Self::TogglePopover { canvas, .. }
            | Self::ScrollIntoView { canvas, .. }
            | Self::SetBinding { canvas, .. }
            | Self::ApplyBindings { canvas, .. }
            | Self::ReplaceCollection { canvas, .. }
            | Self::ApplyCollectionDiff { canvas, .. }
            | Self::ReplaceDrawList { canvas, .. }
            | Self::SetImage { canvas, .. } => *canvas,
        }
    }

    /// Wire bits of the element this writes to, or `None` when it writes to
    /// the document.
    pub fn element(&self) -> Option<u64> {
        match self {
            Self::ClearFocus { .. }
            | Self::SetBinding { .. }
            | Self::ApplyBindings { .. }
            | Self::ReplaceCollection { .. }
            | Self::ApplyCollectionDiff { .. } => None,
            Self::SetTextContent { element, .. }
            | Self::SetAttribute { element, .. }
            | Self::RemoveAttribute { element, .. }
            | Self::SetClass { element, .. }
            | Self::ReplaceClass { element, .. }
            | Self::SetStyleProperty { element, .. }
            | Self::RemoveStyleProperty { element, .. }
            | Self::SetHidden { element, .. }
            | Self::SetEnabled { element, .. }
            | Self::SetValue { element, .. }
            | Self::SetNumber { element, .. }
            | Self::SetValueAsNumber { element, .. }
            | Self::SetChecked { element, .. }
            | Self::SetReadOnly { element, .. }
            | Self::SetInputMode { element, .. }
            | Self::SetExpanded { element, .. }
            | Self::SetSelectedIndex { element, .. }
            | Self::SetSelectedKey { element, .. }
            | Self::SetSelectedKeys { element, .. }
            | Self::SetTextSelection { element, .. }
            | Self::ReplaceSelection { element, .. }
            | Self::SetTextRanges { element, .. }
            | Self::SetTreeExpanded { element, .. }
            | Self::SetState { element, .. }
            | Self::SetScrollOffset { element, .. }
            | Self::Focus { element, .. }
            | Self::Blur { element, .. }
            | Self::ShowModal { element, .. }
            | Self::Close { element, .. }
            | Self::ShowPopover { element, .. }
            | Self::TogglePopover { element, .. }
            | Self::ScrollIntoView { element, .. }
            | Self::ReplaceDrawList { element, .. }
            | Self::SetImage { element, .. } => Some(*element),
        }
    }
}
