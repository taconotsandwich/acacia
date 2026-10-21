//! Compiled binding slots: which authored attribute binds what, to which name.

use acacia_ui_api::{UiBindingId, UiSelectionMode};
use serde::{Deserialize, Serialize};

use crate::compiled::node::CompiledNodeId;
use crate::compiled::strings::CompiledStringId;

/// What one authored binding attribute drives.
///
/// Each target is a distinct typed slot. Nothing converts between them at
/// runtime: an author who wants a selected key writes the selected-key
/// attribute, and a document that binds the wrong one fails to compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CompiledBindingTarget {
    /// The element's writable text slot.
    Text,
    /// A control's value.
    Value,
    /// A control's checked state.
    Checked,
    /// The element's visibility.
    Visible,
    /// The element's enabled state.
    Enabled,
    /// Whether a disclosure or split pane is expanded.
    Expanded,
    /// A single indexed selection.
    SelectedIndex,
    /// A single keyed selection.
    SelectedKey,
    /// A multiple keyed selection.
    SelectedKeys,
    /// The element's image source.
    Image,
    /// The element's bound class name.
    Class,
    /// Whether a text field accepts edits while retaining focus and selection.
    ReadOnly,
    /// Whether a text field restricts its draft to ASCII digits.
    DigitsOnly,
    /// SVG stroke geometry of a vector-path element.
    PathData,
    /// Width of a vector-path stroke, in local pixels.
    StrokeWidth,
    /// Keys the focused element handles itself; `*` claims every key.
    KeyClaims,
}

impl CompiledBindingTarget {
    /// Every target, in declaration order.
    pub const ALL: [Self; 16] = [
        Self::Text,
        Self::Value,
        Self::Checked,
        Self::Visible,
        Self::Enabled,
        Self::Expanded,
        Self::SelectedIndex,
        Self::SelectedKey,
        Self::SelectedKeys,
        Self::Image,
        Self::Class,
        Self::ReadOnly,
        Self::DigitsOnly,
        Self::PathData,
        Self::StrokeWidth,
        Self::KeyClaims,
    ];

    /// The authored attribute that declares this target.
    pub const fn attribute(self) -> &'static str {
        match self {
            Self::Text => "data-bind-text",
            Self::Value => "data-bind-value",
            Self::Checked => "data-bind-checked",
            Self::Visible => "data-bind-visible",
            Self::Enabled => "data-bind-enabled",
            Self::Expanded => "data-bind-expanded",
            Self::SelectedIndex => "data-bind-selected-index",
            Self::SelectedKey => "data-bind-selected-key",
            Self::SelectedKeys => "data-bind-selected-keys",
            Self::Image => "data-bind-image",
            Self::Class => "data-bind-class",
            Self::ReadOnly => "data-bind-readonly",
            Self::DigitsOnly => "data-bind-digits-only",
            Self::PathData => "data-bind-path",
            Self::StrokeWidth => "data-bind-stroke-width",
            Self::KeyClaims => "data-bind-key-claims",
        }
    }

    /// The target `attribute` declares, or `None` when it is not a binding
    /// attribute.
    pub fn from_attribute(attribute: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|target| target.attribute() == attribute)
    }

    /// The selection an element must declare to carry this target, which is
    /// `UiSelectionMode::None` for a target that is not a selection.
    pub const fn selection_mode(self) -> UiSelectionMode {
        match self {
            Self::SelectedIndex | Self::SelectedKey => UiSelectionMode::Single,
            Self::SelectedKeys => UiSelectionMode::Multiple,
            _ => UiSelectionMode::None,
        }
    }

    /// The kind of value this target carries on `element`, or `None` when the
    /// element has no such slot to drive.
    ///
    /// This is the engine's own statement of what an element offers a binding,
    /// so the compiler rejects a binding no runtime could apply rather than
    /// mounting a document that silently drops it.
    pub fn kind_on(self, element: &CompiledBindingSurface<'_>) -> Option<CompiledBindingKind> {
        let selects = self.selection_mode();
        if selects != UiSelectionMode::None && element.selection_mode != selects {
            return None;
        }
        match self {
            Self::Text | Self::Class | Self::KeyClaims => Some(CompiledBindingKind::Text),
            Self::PathData => (element.tag == "vector-path").then_some(CompiledBindingKind::Text),
            Self::StrokeWidth => {
                (element.tag == "vector-path").then_some(CompiledBindingKind::Number)
            }
            Self::Visible | Self::Enabled => Some(CompiledBindingKind::Boolean),
            Self::ReadOnly | Self::DigitsOnly => {
                matches!(element.tag, "input" | "textarea").then_some(CompiledBindingKind::Boolean)
            }
            Self::Value => match element.tag {
                "input" if element.input_type == Some("number") => {
                    Some(CompiledBindingKind::Number)
                }
                "input" | "textarea" => Some(CompiledBindingKind::Text),
                "slider" | "progress" | "split-view" => Some(CompiledBindingKind::Number),
                _ => None,
            },
            Self::Checked => {
                matches!(element.tag, "toggle" | "radio").then_some(CompiledBindingKind::Boolean)
            }
            Self::Expanded => matches!(element.tag, "foldout" | "split-view")
                .then_some(CompiledBindingKind::Boolean),
            Self::Image => (element.tag == "img").then_some(CompiledBindingKind::Asset),
            Self::SelectedIndex => Some(CompiledBindingKind::Integer),
            Self::SelectedKey => Some(CompiledBindingKind::CollectionKey),
            Self::SelectedKeys => Some(CompiledBindingKind::CollectionKeys),
        }
    }
}

/// What one element offers a binding.
///
/// An element's tag says whether it has a value, a checked state or an image
/// source, and its authored `selection-mode` says whether it holds a selection
/// and how many. Nothing here reads a mounted document: the compiler and the
/// editor answer the question the same way, before anything mounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompiledBindingSurface<'a> {
    /// The element's authored tag.
    pub tag: &'a str,
    /// The authored input variant, when this is a field.
    pub input_type: Option<&'a str>,
    /// The selection the element's authored `selection-mode` declares.
    pub selection_mode: UiSelectionMode,
}

/// The kind of value one binding slot carries.
///
/// A slot's kind is decided at compile time by the target and the element
/// declaring it, so applying a value is a check against one number rather than
/// a look at the authored markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CompiledBindingKind {
    /// A true or false state.
    Boolean,
    /// A whole number, such as a selected index.
    Integer,
    /// A real number, such as a slider's value.
    Number,
    /// Text.
    Text,
    /// An asset, such as an image source.
    Asset,
    /// One key into a collection.
    CollectionKey,
    /// Several keys into a collection.
    CollectionKeys,
}

impl CompiledBindingKind {
    /// What this kind is called in a message to an author.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Text => "text",
            Self::Asset => "asset",
            Self::CollectionKey => "collection key",
            Self::CollectionKeys => "collection keys",
        }
    }
}

/// One named slot a document declares, and what it carries.
///
/// The name is the slot: every element that binds it is driven by one write,
/// and the identity is derived from the name, so a consumer reaches the slot
/// without asking a running engine what number it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledBindingSlot {
    /// The identity derived from the slot's name.
    pub id: UiBindingId,
    /// The authored binding name.
    pub name: CompiledStringId,
    /// The kind of value the slot carries.
    pub kind: CompiledBindingKind,
}

/// One compiled binding: an element, the typed target it drives, and the slot
/// that supplies the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledBinding {
    /// The element that carries the binding attribute.
    pub element: CompiledNodeId,
    /// The typed slot the binding drives.
    pub target: CompiledBindingTarget,
    /// Which of the document's binding slots supplies the value.
    pub slot: u32,
}
