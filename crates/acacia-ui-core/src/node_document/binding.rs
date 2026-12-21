//! Binding slots: which authored attribute binds what, to which name.

use std::sync::LazyLock;

use acacia_ui_api::{STATE_PROPERTIES, UIBindingId, UIPropertyAccess, UIPropertyId, UISelectionMode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What an authored binding attribute starts with; the rest names the target.
const BINDING_ATTRIBUTE_PREFIX: &str = "acacia-bind-";

fn binding_suffix(property: UIPropertyId, state_name: &str) -> &str {
    match property {
        UIPropertyId::ENABLED => "disabled",
        UIPropertyId::EXPANDED => "open",
        UIPropertyId::IMAGE => "src",
        UIPropertyId::PATH_DATA => "d",
        UIPropertyId::INPUT_MODE => "inputmode",
        _ => state_name,
    }
}

/// Whether `attribute` writes the Boolean inverse of the property it binds.
pub fn binding_inverts(attribute: &str) -> bool {
    matches!(attribute, "acacia-bind-disabled")
}

static BINDABLE: LazyLock<Vec<(UIPropertyId, String)>> = LazyLock::new(|| {
    STATE_PROPERTIES
        .iter()
        .filter(|row| row.access.allows(UIPropertyAccess::BIND))
        .map(|row| {
            let suffix = binding_suffix(row.id, row.name);
            (row.id, format!("{BINDING_ATTRIBUTE_PREFIX}{suffix}"))
        })
        .collect()
});

/// Every property an authored binding may drive, with the attribute that
/// binds it, ordered by identifier.
pub fn binding_attributes() -> impl Iterator<Item = (UIPropertyId, &'static str)> {
    BINDABLE
        .iter()
        .map(|(property, attribute)| (*property, attribute.as_str()))
}

/// The authored attribute that binds `property`, or `None` when no binding
/// may drive it.
pub fn binding_attribute(property: UIPropertyId) -> Option<&'static str> {
    binding_attributes()
        .find(|(bound, _)| *bound == property)
        .map(|(_, attribute)| attribute)
}

/// The property `attribute` binds, or `None` when it is not a binding
/// attribute.
pub fn bound_property(attribute: &str) -> Option<UIPropertyId> {
    binding_attributes()
        .find(|(_, name)| *name == attribute)
        .map(|(property, _)| property)
}

/// The selection an element must declare for a binding to drive `property`.
pub const fn binding_selection_mode(property: UIPropertyId) -> UISelectionMode {
    match property {
        UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEY => UISelectionMode::Single,
        UIPropertyId::SELECTED_KEYS => UISelectionMode::Multiple,
        _ => UISelectionMode::None,
    }
}

/// What one element offers a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIBindingSurface<'a> {
    pub tag: &'a str,
    pub input_type: Option<&'a str>,
    pub selection_mode: UISelectionMode,
}

impl UIBindingSurface<'_> {
    /// The kind of value a binding carries when it drives `property` on this
    /// element, or `None` when the element has no such slot to drive.
    pub fn kind_of(&self, property: UIPropertyId) -> Option<UIBindingKind> {
        use UIBindingKind as Kind;
        let selects = binding_selection_mode(property);
        if selects != UISelectionMode::None && self.selection_mode != selects {
            return None;
        }
        let tag = self.tag;
        match property {
            UIPropertyId::TEXT | UIPropertyId::CLASS | UIPropertyId::KEY_CLAIMS => Some(Kind::Text),
            UIPropertyId::PATH_DATA => (tag == "path").then_some(Kind::Text),
            UIPropertyId::STROKE_WIDTH => (tag == "path").then_some(Kind::Number),
            UIPropertyId::HIDDEN | UIPropertyId::ENABLED => Some(Kind::Boolean),
            UIPropertyId::READ_ONLY | UIPropertyId::INPUT_MODE => {
                let text_input = tag == "textarea"
                    || (tag == "input"
                        && !matches!(
                            self.input_type.map(str::to_ascii_lowercase).as_deref(),
                            Some("checkbox" | "radio" | "range")
                        ));
                text_input.then_some(if property == UIPropertyId::INPUT_MODE {
                    Kind::Text
                } else {
                    Kind::Boolean
                })
            }
            UIPropertyId::VALUE => match tag {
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
            UIPropertyId::VALUE_AS_NUMBER => (tag == "input"
                && matches!(
                    self.input_type.map(str::to_ascii_lowercase).as_deref(),
                    Some("number" | "range" | "date" | "month" | "week" | "time" | "datetime-local")
                ))
            .then_some(Kind::Number),
            UIPropertyId::CHECKED => (tag == "input"
                && matches!(
                    self.input_type.map(str::to_ascii_lowercase).as_deref(),
                    Some("checkbox" | "radio")
                ))
            .then_some(Kind::Boolean),
            UIPropertyId::EXPANDED => matches!(tag, "details" | "acacia-split-view").then_some(Kind::Boolean),
            UIPropertyId::IMAGE => (tag == "img").then_some(Kind::Asset),
            UIPropertyId::SELECTED_INDEX => Some(Kind::Integer),
            UIPropertyId::SELECTED_KEY => Some(Kind::CollectionKey),
            UIPropertyId::SELECTED_KEYS => Some(Kind::CollectionKeys),
            _ => None,
        }
    }
}

/// The kind of value one binding slot carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UIBindingKind {
    Boolean,
    Integer,
    Number,
    Text,
    Asset,
    CollectionKey,
    CollectionKeys,
}

impl UIBindingKind {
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

/// One named binding slot declared at the document root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIBindingSlotDef {
    pub id: UIBindingId,
    pub name: String,
    pub kind: UIBindingKind,
}

/// What one binding drives on its element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UIBindingTarget {
    Property(UIPropertyId),
    CustomProperty { declaration: u32 },
}

/// One document-level binding attached to an element node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIElementBinding {
    pub element: Uuid,
    pub target: UIBindingTarget,
    pub slot: u32,
    pub inverted: bool,
}
