//! The style properties the editor can author, as the engine describes them.
//!
//! `acacia-ui-style` writes every fact about a canonical longhand down exactly
//! once: its stable identifier, its CSS name, the control an editor offers for
//! its value, and the closed keyword set its grammar accepts. The editor
//! restates none of that and keeps no property list of its own. Authoring code
//! names the properties it offers and asks here what each one is; a name the
//! engine does not implement resolves to nothing rather than to a row the
//! editor invented.

use acacia_ui_style::{
    UiPropertyDescriptor, descriptor, descriptor_by_name, shorthand_css_names, shorthand_longhands,
};

pub use acacia_ui_style::{UiEditorControl, UiPropertyId};

/// One property the editor can author, taken from the registry.
///
/// A longhand carries the registry's own identifier. A shorthand has none,
/// because the cascade never sees one: it is expanded into longhands while the
/// stylesheet is parsed. Both are authorable in CSS source, so both are
/// offered, and both name themselves with the registry's own static name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiStyleAuthoringField {
    id: Option<UiPropertyId>,
    css_name: &'static str,
    control: UiEditorControl,
    keywords: &'static [&'static str],
}

impl UiStyleAuthoringField {
    /// The stable identifier of this longhand, or `None` for a shorthand.
    pub fn id(&self) -> Option<UiPropertyId> {
        self.id
    }

    /// The registry's own CSS name, which is what authoring writes into CSS.
    pub fn css_name(&self) -> &'static str {
        self.css_name
    }

    /// The control an editor offers for this value.
    pub fn control(&self) -> UiEditorControl {
        self.control
    }

    /// The keywords this value accepts, in declaration order. Empty unless the
    /// grammar is a closed keyword set.
    pub fn keywords(&self) -> &'static [&'static str] {
        self.keywords
    }

    /// This property's CSS name as an inspector spells it, so the label can
    /// never name a property other than the one being written.
    pub fn label(&self) -> String {
        let mut label = String::with_capacity(self.css_name.len());
        for word in self.css_name.split('-') {
            if !label.is_empty() {
                label.push(' ');
            }
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                label.extend(first.to_uppercase());
                label.push_str(chars.as_str());
            }
        }
        label
    }
}

/// The property the editor authors under `css_name`, longhand or shorthand, or
/// `None` when the engine implements no such property.
pub fn ui_style_authoring_field(css_name: &str) -> Option<UiStyleAuthoringField> {
    if let Some(row) = descriptor_by_name(css_name) {
        return Some(UiStyleAuthoringField {
            id: Some(row.id()),
            css_name: row.name(),
            control: row.editor_control(),
            keywords: row.keywords(),
        });
    }
    shorthand_css_names()
        .find(|shorthand| *shorthand == css_name)
        .map(|shorthand| UiStyleAuthoringField {
            id: None,
            css_name: shorthand,
            control: shorthand_control(shorthand),
            keywords: &[],
        })
}

/// The control a shorthand is edited with.
///
/// A shorthand writes several longhands at once, so it has no row and no
/// control of its own; it is edited with the one its expansion agrees on, so
/// `border-color` is four colors and edits as a color. Where the longhands
/// disagree, or where each accepts a keyword of its own rather than the
/// shorthand accepting one, the value is free CSS text.
fn shorthand_control(css_name: &str) -> UiEditorControl {
    let mut controls = shorthand_longhands(css_name)
        .into_iter()
        .filter_map(descriptor)
        .map(UiPropertyDescriptor::editor_control);
    let Some(first) = controls.next() else {
        return UiEditorControl::Text;
    };
    if first == UiEditorControl::Keyword || controls.any(|control| control != first) {
        return UiEditorControl::Text;
    }
    first
}

#[cfg(test)]
#[path = "tests/ui_style_properties/mod.rs"]
mod tests;
