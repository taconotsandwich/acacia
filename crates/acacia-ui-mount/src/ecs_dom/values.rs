use acacia_core::Entity;
use acacia_ui_api::UIStateId;
use acacia_ui_paint::UIDynamicSourceId;
use acacia_ui_style::{Declaration, MaterialSource};

use super::UITreeView;
use crate::mounted::{MountedSelection, UISelectionKey};

static EMPTY_SELECTION: MountedSelection = MountedSelection {
    index: None,
    keys: Vec::new(),
};

impl<'a> UITreeView<'a, '_> {
    /// The path data authored on `<path>` (`d`) or synthesized at mount for
    /// `<circle>`, `<line>`, and `<rect>` inside `<svg>`.
    pub fn svg_path(self, entity: Entity) -> Option<&'a str> {
        if self.tag(entity) == "path" {
            self.value(entity, "d")
        } else {
            self.layouts.get(entity).and_then(|l| l.svg_path.as_deref())
        }
    }

    /// One explicit attribute of a mounted element: runtime override, removed
    /// tombstone, or authored attribute, without synthetic panel hiding.
    pub(crate) fn own_attribute(self, entity: Entity, name: &str) -> Option<&'a str> {
        self.elements.get(entity)?.own_attribute(name)
    }

    /// One value of a mounted element: runtime override, authored attribute,
    /// or synthetic `hidden` on unselected tab panels.
    pub fn value(self, entity: Entity, name: &str) -> Option<&'a str> {
        let own = self.own_attribute(entity, name);
        if own.is_none()
            && name.eq_ignore_ascii_case("hidden")
            && crate::systems::controls::panels::is_unselected_panel(self, entity)
        {
            return Some("");
        }
        own
    }

    /// Authored attribute directly from the element's compiled metadata.
    pub fn authored_attribute(self, entity: Entity, name: &str) -> Option<&'a str> {
        self.elements.get(entity)?.authored_attribute(name)
    }

    /// Effective attributes of `entity`: authored attributes merged with
    /// runtime overrides and removals.
    pub fn attributes(self, entity: Entity) -> Vec<(String, String)> {
        let Some(element) = self.elements.get(entity) else {
            return Vec::new();
        };
        let mut attributes = element.authored_attributes.clone();
        attributes.retain(|(name, _)| !element.removed.contains(name));
        if self.value(entity, "hidden").is_some() && !attributes.iter().any(|(name, _)| name == "hidden") {
            attributes.push(("hidden".to_owned(), String::new()));
        }
        for (name, value) in &element.values {
            match attributes.iter_mut().find(|(slot, _)| slot == name) {
                Some(slot) => slot.1.clone_from(value),
                None => attributes.push((name.clone(), value.clone())),
            }
        }
        attributes
    }

    /// Whether this control is checked (`checked` attribute or selected
    /// `<option>`).
    pub fn is_checked(self, entity: Entity) -> bool {
        if crate::systems::controls::select::option_owner(self, entity).is_some() {
            return self.is_selected(entity);
        }
        matches!(self.value(entity, "checked"), Some(value) if value != "false" && value != "mixed")
    }

    /// Whether this control matches `:indeterminate`.
    pub fn is_indeterminate(self, entity: Entity) -> bool {
        if crate::systems::controls::progress::is_progress(self, entity) {
            return crate::systems::controls::progress::is_indeterminate(self, entity);
        }
        matches!(self.value(entity, "checked"), Some("mixed"))
    }

    /// Whether `entity` is selected by its parent container or `<select>`.
    pub fn is_selected(self, entity: Entity) -> bool {
        if let Some(owner) = crate::systems::controls::select::option_owner(self, entity) {
            return self
                .selection(owner)
                .keys
                .contains(&crate::systems::controls::select::key(self, entity));
        }
        let Some(parent) = self.parent(entity) else {
            return false;
        };
        if let Some(selected) = crate::systems::controls::panels::is_selected(self, entity) {
            return selected;
        }
        let selection = self.selection(parent);
        if let Some(key) = self.item_key(entity) {
            if !selection.keys.is_empty() {
                return selection.keys.contains(key);
            }
            return selection.keys.contains(key)
                || selection
                    .index
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|position| {
                        self.element_children(parent)
                            .filter(|&child| self.item_key(child).is_some())
                            .nth(position)
                    })
                    == Some(entity);
        }
        let by_index = selection.index.and_then(|index| {
            let position = usize::try_from(index).ok()?;
            self.element_children(parent).nth(position)
        });
        if by_index == Some(entity) {
            return true;
        }
        let Some(value) = self.value(entity, "value") else {
            return false;
        };
        selection.keys.iter().any(|key| match key {
            UISelectionKey::Text(text) => text == value,
            UISelectionKey::Integer(number) => value.parse::<i64>().is_ok_and(|parsed| parsed == *number),
        })
    }

    /// Whether this control carries a truthy `disabled` attribute.
    pub fn is_disabled(self, entity: Entity) -> bool {
        matches!(self.value(entity, "disabled"), Some(value) if value != "false")
    }

    /// Text stored directly at `entity`: text node run, runtime element text
    /// slot, or `<input>` button label.
    pub fn text(self, entity: Entity) -> Option<&'a str> {
        if let Some(text) = self.texts.get(entity) {
            return Some(text.text());
        }
        self.elements
            .get(entity)
            .and_then(|el| el.text.as_deref())
            .or_else(|| crate::systems::controls::input_button_label(self, entity))
    }

    /// The element's own text across its direct text runs or writable slot.
    pub fn direct_text_content(self, entity: Entity) -> Option<String> {
        if let Some(element) = self.elements.get(entity) {
            if let Some(text) = element.text.as_deref() {
                return Some(text.to_owned());
            }
            if element.tag == "input" && crate::systems::controls::is_text_input(self, entity) {
                return self.value(entity, "value").map(str::to_owned);
            }
        }
        let mut content = String::new();
        let mut found = false;
        for child in self.direct_text_nodes(entity) {
            if let Some(text) = self.text(child) {
                content.push_str(text);
                found = true;
            }
        }
        found.then_some(content)
    }

    /// Active class list of `entity`.
    pub fn classes(self, entity: Entity) -> &'a [String] {
        self.elements.get(entity).map_or(&[], |el| el.classes())
    }

    /// Active `:state(...)` identifiers on `entity`, sorted ascending.
    pub fn custom_states(self, entity: Entity) -> &'a [UIStateId] {
        self.elements.get(entity).map_or(&[], |el| el.custom_states.as_slice())
    }

    /// Whether `entity` carries custom state `state`.
    pub fn has_custom_state(self, entity: Entity, state: UIStateId) -> bool {
        self.elements.get(entity).is_some_and(|el| el.has_custom_state(state))
    }

    /// Dynamic image source attached to `entity`, if any.
    pub fn dynamic_image(self, entity: Entity) -> Option<UIDynamicSourceId> {
        match self.image_source(entity) {
            Some(acacia_ui_paint::UIImageSource::Dynamic(id)) => Some(*id),
            _ => None,
        }
    }

    /// Package-owned replaced image source on `entity`, if any.
    pub fn image_source(self, entity: Entity) -> Option<&'a acacia_ui_paint::UIImageSource> {
        self.layouts.get(entity).and_then(|l| l.image_source.as_ref())
    }

    pub fn image_placement(self, entity: Entity) -> Option<acacia_ui_paint::UIImagePlacement> {
        self.layouts.get(entity).and_then(|l| l.image_placement)
    }

    /// Selection held by `entity`, or an empty selection.
    pub fn selection(self, entity: Entity) -> &'a MountedSelection {
        self.controls.get(entity).map_or(&EMPTY_SELECTION, |c| &c.selection)
    }

    /// Whether `entity` carries the HTML `hidden` attribute.
    pub fn is_hidden(self, entity: Entity) -> bool {
        matches!(self.value(entity, "hidden"), Some(value) if value != "false")
    }

    /// Effective custom material of `entity`.
    pub fn material_source(self, entity: Entity) -> MaterialSource {
        self.style(entity).material.clone()
    }
}

pub(crate) fn format_inline_style(decls: &[Declaration]) -> String {
    let mut out = String::new();
    let mut last_authored: Option<(acacia_ui_style::SpecifiedOrigin, &str)> = None;
    for decl in decls {
        if decl.value.custom_property().is_some() {
            if !out.is_empty() {
                out.push_str("; ");
            }
            decl.write_custom_property(&mut out);
            last_authored = None;
            continue;
        }
        let key = (decl.value.origin(), decl.value.written_as());
        if last_authored == Some(key) {
            continue;
        }
        last_authored = Some(key);
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(decl.value.written_as());
        out.push_str(": ");
        out.push_str(decl.value.css());
        if decl.important {
            out.push_str(" !important");
        }
    }
    out
}
