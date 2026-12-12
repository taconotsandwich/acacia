//! Compiled binding slots: which authored attribute binds what, to which name.

use std::sync::LazyLock;

use acacia_ui_api::{STATE_PROPERTIES, UiBindingId, UiPropertyAccess, UiPropertyId, UiSelectionMode};
use serde::{Deserialize, Serialize};

use crate::compiled::node::CompiledNodeId;
use crate::compiled::strings::CompiledStringId;

/// What an authored binding attribute starts with; the rest names the target.
const BINDING_ATTRIBUTE_PREFIX: &str = "acacia-bind-";

/// The attribute suffix under `acacia-bind-` for one bindable property.
fn binding_suffix(property: UiPropertyId, state_name: &str) -> &str {
    match property {
        UiPropertyId::ENABLED => "disabled",
        UiPropertyId::VISIBLE => "hidden",
        UiPropertyId::EXPANDED => "open",
        UiPropertyId::IMAGE => "src",
        UiPropertyId::PATH_DATA => "d",
        UiPropertyId::INPUT_MODE => "inputmode",
        _ => state_name,
    }
}

/// Whether `attribute` writes the Boolean inverse of the property it binds.
///
/// `acacia-bind-disabled` and `acacia-bind-hidden` carry negated web names
/// while driving [`UiPropertyId::ENABLED`] and [`UiPropertyId::VISIBLE`].
pub fn binding_inverts(attribute: &str) -> bool {
    matches!(attribute, "acacia-bind-disabled" | "acacia-bind-hidden")
}

/// Every property a binding may drive beside the attribute that binds it.
///
/// What a binding drives is a property, and whether one may is that
/// property's own `bind` access, so this is read from the property table
/// rather than kept as a second list beside it.
static BINDABLE: LazyLock<Vec<(UiPropertyId, String)>> = LazyLock::new(|| {
    STATE_PROPERTIES
        .iter()
        .filter(|row| row.access.allows(UiPropertyAccess::BIND))
        .map(|row| {
            let suffix = binding_suffix(row.id, row.name);
            (row.id, format!("{BINDING_ATTRIBUTE_PREFIX}{suffix}"))
        })
        .collect()
});

/// Every property an authored binding may drive, with the attribute that
/// binds it, ordered by identifier.
pub fn binding_attributes() -> impl Iterator<Item = (UiPropertyId, &'static str)> {
    BINDABLE
        .iter()
        .map(|(property, attribute)| (*property, attribute.as_str()))
}

/// The authored attribute that binds `property`, or `None` when no binding
/// may drive it.
pub fn binding_attribute(property: UiPropertyId) -> Option<&'static str> {
    binding_attributes()
        .find(|(bound, _)| *bound == property)
        .map(|(_, attribute)| attribute)
}

/// The property `attribute` binds, or `None` when it is not a binding
/// attribute.
pub fn bound_property(attribute: &str) -> Option<UiPropertyId> {
    binding_attributes()
        .find(|(_, name)| *name == attribute)
        .map(|(property, _)| property)
}

/// The selection an element must declare for a binding to drive `property`,
/// which is `UiSelectionMode::None` for a property that is not a selection.
pub const fn binding_selection_mode(property: UiPropertyId) -> UiSelectionMode {
    match property {
        UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEY => UiSelectionMode::Single,
        UiPropertyId::SELECTED_KEYS => UiSelectionMode::Multiple,
        _ => UiSelectionMode::None,
    }
}

/// What one element offers a binding.
///
/// An element's tag says whether it has a value, a checked state or an image
/// source, and its authored `aria-multiselectable` or `multiple` says whether it
/// holds a selection and how many. Nothing here reads a mounted document: the
/// compiler and the editor answer the question the same way, before anything
/// mounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompiledBindingSurface<'a> {
    /// The element's authored tag.
    pub tag: &'a str,
    /// The authored input variant, when this is a field.
    pub input_type: Option<&'a str>,
    /// The selection the element's authored selection attributes declare.
    pub selection_mode: UiSelectionMode,
}

impl CompiledBindingSurface<'_> {
    /// The kind of value a binding carries when it drives `property` on this
    /// element, or `None` when the element has no such slot to drive.
    ///
    /// This is the engine's own statement of what an element offers a binding,
    /// so the compiler rejects a binding no runtime could apply rather than
    /// mounting a document that silently drops it.
    pub fn kind_of(&self, property: UiPropertyId) -> Option<CompiledBindingKind> {
        use CompiledBindingKind as Kind;
        let selects = binding_selection_mode(property);
        if selects != UiSelectionMode::None && self.selection_mode != selects {
            return None;
        }
        let tag = self.tag;
        match property {
            UiPropertyId::TEXT | UiPropertyId::CLASS | UiPropertyId::KEY_CLAIMS => Some(Kind::Text),
            UiPropertyId::PATH_DATA => (tag == "path").then_some(Kind::Text),
            UiPropertyId::STROKE_WIDTH => (tag == "path").then_some(Kind::Number),
            UiPropertyId::VISIBLE | UiPropertyId::ENABLED => Some(Kind::Boolean),
            UiPropertyId::READ_ONLY | UiPropertyId::INPUT_MODE => {
                let text_input = tag == "textarea"
                    || (tag == "input"
                        && !matches!(
                            self.input_type.map(str::to_ascii_lowercase).as_deref(),
                            Some("checkbox" | "radio" | "range")
                        ));
                text_input.then_some(if property == UiPropertyId::INPUT_MODE {
                    Kind::Text
                } else {
                    Kind::Boolean
                })
            }
            UiPropertyId::VALUE => match tag {
                "input"
                    if matches!(
                        self.input_type.map(str::to_ascii_lowercase).as_deref(),
                        Some("number" | "range")
                    ) =>
                {
                    Some(Kind::Number)
                }
                "input"
                    if matches!(
                        self.input_type.map(str::to_ascii_lowercase).as_deref(),
                        Some("checkbox" | "radio")
                    ) =>
                {
                    None
                }
                "input" | "textarea" => Some(Kind::Text),
                "progress" | "acacia-split-view" => Some(Kind::Number),
                _ => None,
            },
            // HTML gives `valueAsNumber` to the inputs whose value reads as
            // a number.
            UiPropertyId::VALUE_AS_NUMBER => (tag == "input"
                && matches!(
                    self.input_type.map(str::to_ascii_lowercase).as_deref(),
                    Some("number" | "range" | "date" | "month" | "week" | "time" | "datetime-local")
                ))
            .then_some(Kind::Number),
            UiPropertyId::CHECKED => (tag == "input"
                && matches!(
                    self.input_type.map(str::to_ascii_lowercase).as_deref(),
                    Some("checkbox" | "radio")
                ))
            .then_some(Kind::Boolean),
            UiPropertyId::EXPANDED => matches!(tag, "details" | "acacia-split-view").then_some(Kind::Boolean),
            UiPropertyId::IMAGE => (tag == "img").then_some(Kind::Asset),
            UiPropertyId::SELECTED_INDEX => Some(Kind::Integer),
            UiPropertyId::SELECTED_KEY => Some(Kind::CollectionKey),
            UiPropertyId::SELECTED_KEYS => Some(Kind::CollectionKeys),
            _ => None,
        }
    }
}

/// The kind of value one binding slot carries.
///
/// A slot's kind is decided at compile time by the property and the element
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

/// What one compiled binding drives on its element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompiledBindingTarget {
    /// A typed state or control property.
    Property(UiPropertyId),
    /// One custom property declaration in the element's compiled `inline_style`.
    CustomProperty { declaration: u32 },
}

/// One compiled binding: an element, what it drives, and the slot that
/// supplies the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledBinding {
    /// The element that carries the binding attribute.
    pub element: CompiledNodeId,
    /// The property or inline custom property the binding drives.
    pub target: CompiledBindingTarget,
    /// Which of the document's binding slots supplies the value.
    pub slot: u32,
    /// Whether to negate the Boolean slot value before driving `target`.
    pub inverted: bool,
}
