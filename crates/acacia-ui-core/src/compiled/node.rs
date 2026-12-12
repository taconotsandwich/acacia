//! Compiled node topology: what the author wrote, normalized.

use acacia_ui_api::UiEventSet;
use serde::{Deserialize, Serialize};

use crate::compiled::component::CompiledInstanceId;
use crate::compiled::strings::CompiledStringId;
use crate::compiled::style::CompiledDeclaration;

/// A node in a compiled document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CompiledNodeId(u32);

impl CompiledNodeId {
    /// The id at `index`.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// This id's index into the node table.
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// One authored node: an element or a run of text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledNode {
    /// The node's parent, or `None` for the document root.
    pub parent: Option<CompiledNodeId>,
    /// The component expansion this node was copied into, or `None` when the
    /// author wrote it where it stands.
    pub instance: Option<CompiledInstanceId>,
    /// What this node is.
    pub kind: CompiledNodeKind,
}

/// The two kinds of authored node a document contains.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CompiledNodeKind {
    /// An element, with its authored attributes and children.
    Element(CompiledElement),
    /// A run of authored text.
    Text(CompiledStringId),
}

/// One authored element.
///
/// Everything a consumer matches on is normalized here: the tag, the `id`
/// attribute, the split class list, and the parsed `style` attribute. Nothing
/// downstream splits or reparses an attribute string.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledElement {
    /// The element's tag name.
    pub tag: CompiledStringId,
    /// The authored `id` attribute, when present.
    pub dom_id: Option<CompiledStringId>,
    /// The authored `class` attribute, split into class names.
    pub classes: Vec<CompiledStringId>,
    /// The authored `acacia-id`, when present.
    pub local_id: Option<CompiledStringId>,
    /// Every other authored attribute, in source order.
    pub attributes: Vec<CompiledAttribute>,
    /// The `style` attribute's declarations, parsed at compile time.
    pub inline_style: Vec<CompiledDeclaration>,
    /// The events this element asked to hear from its descendants, one bit
    /// per `(event, phase)` pair.
    pub on_events: UiEventSet,
    /// The events that go no further up than this element, one bit per
    /// `(event, phase)` pair.
    pub stop_events: UiEventSet,
    /// Events observed at this element on the way to their target.
    pub capture_events: UiEventSet,
    /// Events that stop at this element on the way to their target.
    pub capture_stop_events: UiEventSet,
    /// Whether this element is the compiler-synthesized picker node inside a `<select>`.
    pub is_select_picker: bool,
    /// Element and text children, in source order.
    pub children: Vec<CompiledNodeId>,
}

/// One authored attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledAttribute {
    /// The attribute name.
    pub name: CompiledStringId,
    /// The attribute value.
    pub value: CompiledStringId,
}

/// One authored `acacia-id`, resolved to the element that carries it.
///
/// An identity names one element in one scope, and the scope is the element's
/// own component instance. One identity written in a component body becomes
/// one entry per expansion of that body: the copies are told apart by the
/// instance they stand in, never by their place in the node table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledLocalId {
    /// The authored identity.
    pub name: CompiledStringId,
    /// The element it names.
    pub element: CompiledNodeId,
}
