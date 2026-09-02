//! Compiled binding slots: which authored attribute binds what.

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
}

impl CompiledBindingTarget {
    /// Every target, in declaration order.
    pub const ALL: [Self; 10] = [
        Self::Text,
        Self::Value,
        Self::Checked,
        Self::Visible,
        Self::Enabled,
        Self::SelectedIndex,
        Self::SelectedKey,
        Self::SelectedKeys,
        Self::Image,
        Self::Class,
    ];

    /// The authored attribute that declares this target.
    pub const fn attribute(self) -> &'static str {
        match self {
            Self::Text => "data-bind-text",
            Self::Value => "data-bind-value",
            Self::Checked => "data-bind-checked",
            Self::Visible => "data-bind-visible",
            Self::Enabled => "data-bind-enabled",
            Self::SelectedIndex => "data-bind-selected-index",
            Self::SelectedKey => "data-bind-selected-key",
            Self::SelectedKeys => "data-bind-selected-keys",
            Self::Image => "data-bind-image",
            Self::Class => "data-bind-class",
        }
    }

    /// The target `attribute` declares, or `None` when it is not a binding
    /// attribute.
    pub fn from_attribute(attribute: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|target| target.attribute() == attribute)
    }
}

/// One compiled binding: an element, the slot it binds, and the declared name
/// the consumer supplies values under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledBinding {
    /// The element that carries the binding attribute.
    pub element: CompiledNodeId,
    /// The typed slot the binding drives.
    pub target: CompiledBindingTarget,
    /// The declared binding name.
    pub name: CompiledStringId,
}
