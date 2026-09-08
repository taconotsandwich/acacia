//! What a mounted instance made of the document: control values, text, classes,
//! custom states and style overrides.
//!
//! Every write here is the instance's. The authored document keeps saying what
//! the author wrote, so a reload or a second mount of the same document starts
//! from the authored baseline again.

use acacia_ui_api::{UiElementId, UiPropertyId, UiStateId, UiStyleValue};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiDynamicSourceId;
use acacia_ui_style::{descriptor, presentation_declaration, Declaration};

use super::{MountedDom, MountedUiInstance, UiHandleRefusal};

/// One record's stable identity, as the instance that selected it holds it.
///
/// The wire spelling of a key is `UiCollectionKey`, whose text points into the
/// message arena it travelled in. This is the same key owned by the mounted
/// instance, so a selection outlives the message that set it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum UiSelectionKey {
    /// A stable integer key.
    Integer(i64),
    /// A stable text key.
    Text(String),
}

/// What one element has selected.
///
/// A selection is one fact with two spellings: the position of a record among
/// the ones the element was given, or the key of the record itself. Only the
/// spelling that was written is kept -- until an element is given records there
/// is nothing to translate a position into a key with -- so writing one clears
/// the other, and reading the other answers with nothing rather than a guess.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MountedSelection {
    /// The selected position, when the selection was written as one.
    pub index: Option<i64>,
    /// The selected keys, when the selection was written as keys. At most one
    /// while the element selects a single record.
    pub keys: Vec<UiSelectionKey>,
}

impl<'a> MountedDom<'a> {
    /// One value of a mounted element: what was written at runtime, or the
    /// authored attribute it started from.
    ///
    /// Control state (`checked`, `value`, `min`, `max`, `disabled`) is read
    /// through here, so a mounted control answers with what it holds now while
    /// the document keeps saying what it was authored with.
    pub fn value(self, idx: u32, name: &str) -> Option<&'a str> {
        self.nodes[idx as usize]
            .values
            .iter()
            .find(|(value_name, _)| value_name == name)
            .map(|(_, value)| value.as_str())
            .or_else(|| self.dom.nodes[idx as usize].attribute(name))
    }

    /// Every value this element answers with: the authored attributes it was
    /// given, with whatever was written at runtime in their place.
    ///
    /// Reading them one by one is what the runtime does; this is for a consumer
    /// that mirrors the whole element, such as the editor's Game View.
    pub fn attributes(self, idx: u32) -> Vec<(String, String)> {
        let mut attributes = self.dom.nodes[idx as usize].attributes.clone();
        for (name, value) in &self.nodes[idx as usize].values {
            match attributes.iter_mut().find(|(slot, _)| slot == name) {
                Some(slot) => slot.1.clone_from(value),
                None => attributes.push((name.clone(), value.clone())),
            }
        }
        attributes
    }

    /// Whether this control is checked. A `checked` value counts as checked
    /// unless it is exactly `"false"` or `"mixed"`, so authored `checked`,
    /// `checked="true"` and `checked="checked"` are all on while the native
    /// toggle path writes an explicit `"true"`/`"false"`.
    pub fn is_checked(self, idx: u32) -> bool {
        matches!(self.value(idx, "checked"), Some(value) if value != "false" && value != "mixed")
    }

    /// Whether this control can say neither one thing nor the other.
    ///
    /// `checked="mixed"` is the third answer a checkbox can give: a box
    /// standing for several others, some of which are on. It is spelled in the
    /// same value the other two are so that a control has one state and not
    /// two that could disagree, which is why `is_checked` refuses it. A control
    /// holding a number rather than a state says the same thing by being
    /// written `indeterminate`: a progress bar reporting work that cannot say
    /// how far along it is.
    pub fn is_indeterminate(self, idx: u32) -> bool {
        matches!(self.value(idx, "checked"), Some("mixed"))
            || matches!(self.value(idx, "indeterminate"), Some(value) if value != "false")
    }

    /// Whether this element is one of the records its parent has selected.
    ///
    /// What is selected is held by the element that selects, in whichever of
    /// the two spellings was written, so this reads the parent's selection and
    /// asks whether it names this child: a position among the parent's element
    /// children, or a key, which for an authored child is its `value`. An
    /// element whose parent selects nothing is not selected, and neither is a
    /// root, which has no parent to be selected by.
    pub fn is_selected(self, idx: u32) -> bool {
        if let Some(owner) = crate::systems::controls::select::option_owner(self, idx) {
            return self
                .selection(owner)
                .keys
                .contains(&crate::systems::controls::select::key(self, idx));
        }
        let Some(parent) = self.dom.nodes[idx as usize].parent else {
            return false;
        };
        if let Some(selected) = crate::systems::controls::panels::is_selected(self, idx) {
            return selected;
        }
        let selection = self.selection(parent);
        if let Some(key) = &self.nodes[idx as usize].item_key {
            if !selection.keys.is_empty() {
                return selection.keys.contains(key);
            }
            return selection.keys.contains(key)
                || selection
                    .index
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|position| {
                        self.dom
                            .element_children(parent)
                            .filter(|&child| self.nodes[child as usize].item_key.is_some())
                            .nth(position)
                    })
                    == Some(idx);
        }
        let by_index = selection.index.and_then(|index| {
            let position = usize::try_from(index).ok()?;
            self.dom.element_children(parent).nth(position)
        });
        if by_index == Some(idx) {
            return true;
        }
        let Some(value) = self.value(idx, "value") else {
            return false;
        };
        selection.keys.iter().any(|key| match key {
            UiSelectionKey::Text(text) => text == value,
            UiSelectionKey::Integer(number) => {
                value.parse::<i64>().is_ok_and(|parsed| parsed == *number)
            }
        })
    }

    /// Whether this control is disabled and must not respond to input.
    pub fn is_disabled(self, idx: u32) -> bool {
        matches!(self.value(idx, "disabled"), Some(value) if value != "false")
    }

    /// The run stored at this index: an authored text node, or the writable
    /// slot of an element authored empty. Neither form changes DOM topology.
    pub fn text(self, idx: u32) -> Option<&'a str> {
        let node = &self.dom.nodes[idx as usize];
        self.nodes[idx as usize]
            .text
            .as_deref()
            .or_else(|| node.text())
    }

    /// The element's own text, across its direct text runs.
    ///
    /// An element whose writable text slot holds no authored run keeps its
    /// runtime text on the element itself, which is what this answers with.
    pub fn direct_text_content(self, idx: u32) -> Option<String> {
        if !self.dom.nodes[idx as usize].is_text() {
            if let Some(text) = self.nodes[idx as usize].text.as_deref() {
                return Some(text.to_owned());
            }
            if self.node(idx).tag == "input" {
                return self.value(idx, "value").map(str::to_owned);
            }
        }
        let mut content = String::new();
        let mut found = false;
        for child in self.dom.direct_text_nodes(idx) {
            if let Some(text) = self.text(child) {
                content.push_str(text);
                found = true;
            }
        }
        found.then_some(content)
    }

    /// The classes this element matches with: the runtime list once a class was
    /// toggled, the authored one until then.
    pub fn classes(self, idx: u32) -> &'a [String] {
        match self.nodes[idx as usize].classes.as_deref() {
            Some(classes) => classes,
            None => &self.dom.nodes[idx as usize].classes,
        }
    }

    /// The custom presentation states set on this element, in ascending
    /// identifier order.
    ///
    /// They are the identifiers the one interned store handed out, which is
    /// what `:state()` matches against: nothing here keeps the names.
    pub fn custom_states(self, idx: u32) -> &'a [UiStateId] {
        &self.nodes[idx as usize].custom_states
    }

    /// Whether one custom presentation state is set on this element.
    pub fn has_custom_state(self, idx: u32, state: UiStateId) -> bool {
        self.nodes[idx as usize]
            .custom_states
            .binary_search(&state)
            .is_ok()
    }

    /// The style overrides written onto this element at runtime.
    pub fn presentation(self, idx: u32) -> &'a [Declaration] {
        &self.nodes[idx as usize].presentation
    }

    /// The dynamic image source attached to this element, when a package
    /// attached one.
    pub fn dynamic_image(self, idx: u32) -> Option<UiDynamicSourceId> {
        match self.image_source(idx) {
            Some(acacia_ui_paint::UiImageSource::Dynamic(id)) => Some(*id),
            _ => None,
        }
    }

    /// The package-owned image replacing this element's authored content.
    pub fn image_source(self, idx: u32) -> Option<&'a acacia_ui_paint::UiImageSource> {
        self.nodes[idx as usize].image_source.as_ref()
    }

    pub fn image_placement(self, idx: u32) -> Option<acacia_ui_paint::UiImagePlacement> {
        self.nodes[idx as usize].image_placement
    }

    /// What the element at `idx` has selected. An element that selects nothing
    /// holds an empty selection.
    pub fn selection(self, idx: u32) -> &'a MountedSelection {
        &self.nodes[idx as usize].selection
    }

    /// Whether the runtime shows the node at `idx`. This is the runtime gate
    /// alone: a node the author hid is not shown whatever this answers.
    pub fn is_visible(self, idx: u32) -> bool {
        self.nodes[idx as usize].visible
    }
}

impl MountedUiInstance {
    /// One value of a mounted element, by node index.
    pub fn value_at(&self, idx: u32, name: &str) -> Option<&str> {
        self.view().value(idx, name)
    }

    /// Whether the control at `idx` is checked.
    pub fn is_checked(&self, idx: u32) -> bool {
        self.view().is_checked(idx)
    }

    /// Whether the control at `idx` is disabled.
    pub fn is_disabled(&self, idx: u32) -> bool {
        self.view().is_disabled(idx)
    }

    /// The text one text node displays.
    pub fn text_at(&self, idx: u32) -> Option<&str> {
        self.view().text(idx)
    }

    /// The element's own text, across its direct text runs.
    pub fn direct_text_content(&self, idx: u32) -> Option<String> {
        self.view().direct_text_content(idx)
    }

    /// The classes the element at `idx` matches with.
    pub fn classes_at(&self, idx: u32) -> &[String] {
        self.view().classes(idx)
    }

    /// The custom presentation states set on the element at `idx`.
    pub fn custom_states_at(&self, idx: u32) -> &[UiStateId] {
        self.view().custom_states(idx)
    }

    /// Whether the element at `idx` has one custom presentation state.
    pub fn custom_state_at(&self, idx: u32, state: UiStateId) -> bool {
        self.view().has_custom_state(idx, state)
    }

    /// Set or clear one custom presentation state on the element at `idx`,
    /// reporting whether it changed.
    ///
    /// A state is one of the things rules select on, so a change costs what a
    /// class toggle costs: this element restyles, and so does everything that
    /// inherits from it. Nothing else is recomputed, because a state is not a
    /// value, a box or a glyph.
    pub fn write_custom_state_at(&mut self, idx: u32, state: UiStateId, enabled: bool) -> bool {
        let states = &mut self.nodes[idx as usize].custom_states;
        let changed = match (states.binary_search(&state), enabled) {
            (Err(slot), true) => {
                states.insert(slot, state);
                true
            }
            (Ok(slot), false) => {
                states.remove(slot);
                true
            }
            _ => false,
        };
        if changed {
            // Restyling computes what the rules this state matches actually
            // cost.
            self.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
        }
        changed
    }

    /// The dynamic image source attached to the element at `idx`.
    pub fn dynamic_image_at(&self, idx: u32) -> Option<UiDynamicSourceId> {
        self.view().dynamic_image(idx)
    }

    /// Attach or clear the dynamic image source the element at `idx` draws,
    /// reporting whether it changed.
    ///
    /// The node repaints when it changes: what it draws is a different image
    /// from what it drew, and its box is unchanged, so this costs a repaint and
    /// no relayout.
    pub fn set_dynamic_image_at(&mut self, idx: u32, source: Option<UiDynamicSourceId>) -> bool {
        self.set_image_source_at(idx, source.map(acacia_ui_paint::UiImageSource::Dynamic))
    }

    pub(crate) fn set_image_source_at(
        &mut self,
        idx: u32,
        source: Option<acacia_ui_paint::UiImageSource>,
    ) -> bool {
        if self.nodes[idx as usize].image_source == source {
            return false;
        }
        self.nodes[idx as usize].image_source = source;
        self.mark_dirty(idx, DirtyFlags::PAINT_DIRTY);
        true
    }

    /// Whether the runtime shows the node at `idx`.
    pub fn is_visible_at(&self, idx: u32) -> bool {
        self.view().is_visible(idx)
    }

    /// Open or close the runtime visibility gate on the node at `idx`,
    /// reporting whether it changed.
    ///
    /// The gate is applied where styles resolve, so what closing it costs is
    /// what `display: none` costs, computed from the longhand's own damage like
    /// any other style change.
    pub fn set_visible_at(&mut self, idx: u32, visible: bool) -> bool {
        if self.nodes[idx as usize].visible == visible {
            return false;
        }
        self.nodes[idx as usize].visible = visible;
        self.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
        true
    }

    /// Write one value onto a mounted element, reporting whether it changed.
    ///
    /// What the write costs to lay out or paint is not decided here: a caller
    /// that knows marks it. What it costs a reader is not the caller's to know
    /// -- a mounted value is control state, and a control that changed says
    /// something else -- so the semantic derivation is staled here, and so is
    /// the style of any element whose value a selector reads.
    pub fn set_value_at(&mut self, idx: u32, name: &str, value: &str) -> bool {
        if self.view().value(idx, name) == Some(value) {
            return false;
        }
        let values = &mut self.nodes[idx as usize].values;
        match values.iter_mut().find(|(slot, _)| slot == name) {
            Some(slot) => slot.1 = value.to_owned(),
            None => values.push((name.to_owned(), value.to_owned())),
        }
        crate::systems::controls::panels::value_changed(self, idx, name);
        crate::systems::controls::split::value_changed(self, idx, name);
        self.nodes[idx as usize]
            .dirty
            .insert(DirtyFlags::SEMANTICS_DIRTY);
        if name == "indeterminate" {
            self.mark_dirty(idx, DirtyFlags::PAINT_DIRTY);
        }
        // These five are the values a selector asks about, so writing one is a
        // restyle of the element and everything under it: `checked` answers
        // `:checked` and `:indeterminate`, `indeterminate` answers
        // `:indeterminate` for a control holding a number, `disabled` answers
        // `:disabled`, `placeholder` decides whether a field is showing a hint,
        // and a child's `value` is the key its parent's selection names it by.
        // Every other value is control state no rule can match on.
        if matches!(
            name,
            "checked" | "indeterminate" | "disabled" | "placeholder" | "value"
        ) {
            self.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
        }
        true
    }

    /// Replace the text of an element's writable text slot, reporting whether
    /// it changed.
    ///
    /// An element with element children or several text runs holds no slot: the
    /// write is refused before anything is stored, because there is no single
    /// run it could be. The slot's authored run is where the text goes when the
    /// document holds one; an element authored empty keeps it on itself.
    pub fn write_text_at(&mut self, element: u32, value: &str) -> Result<bool, UiHandleRefusal> {
        let slot = self
            .text_slot_of(element)
            .ok_or(UiHandleRefusal::NotWritableText)?;
        if self.view().direct_text_content(element).as_deref() == Some(value) {
            return Ok(false);
        }
        let was_empty = self
            .view()
            .direct_text_content(element)
            .unwrap_or_default()
            .is_empty();
        let target = slot.text.unwrap_or(element);
        self.nodes[target as usize].text = Some(value.to_owned());
        self.mark_dirty(target, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        self.nodes[element as usize].mark(DirtyFlags::PAINT_DIRTY);
        // A field that stopped being empty stopped showing its placeholder, and
        // that is something rules select on. Only the crossing costs a restyle:
        // text replaced by other text displays the same way.
        if was_empty != value.is_empty() {
            self.mark_dirty(element, DirtyFlags::STYLE_DIRTY);
        }
        crate::systems::controls::field_variant::accept_number(self, element, value);
        if slot.text.is_none()
            && !self.inline_layout.manages(element)
            && !self.inline_layout.contexts.contains_key(&element)
            && !crate::systems::controls::is_text_input(self.view(), element)
            && !crate::systems::controls::select::is_select(self.view(), element)
        {
            // Only the first write needs an anonymous formatting context.
            // Rebuild derived layout, never the immutable document topology.
            self.rebuild_layout_scaffold();
        }
        Ok(true)
    }

    /// Write one canonical longhand onto a mounted element, as if the author
    /// had written it inline, reporting whether it changed.
    ///
    /// The value is canonical data, not text: the longhand's own registry row
    /// says which payload kinds and which keywords it takes, and a value it
    /// does not take is refused here rather than stored and dropped later.
    /// Nothing is parsed, so a runtime override can never read a custom
    /// property or a unit whose meaning depends on the element -- what a
    /// caller writes is what the cascade resolves.
    ///
    /// `arena` holds the bytes any reference in `value` points into.
    pub fn write_style_at(
        &mut self,
        element: u32,
        property: UiPropertyId,
        value: &UiStyleValue,
        arena: &[u8],
    ) -> Result<bool, UiHandleRefusal> {
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        // A payload of the wrong kind and a keyword this longhand does not
        // accept are the same answer to the caller: the value is not one this
        // longhand takes.
        let parsed = longhand
            .declaration_from_value(value, arena)
            .map_err(|_| UiHandleRefusal::UnsupportedValue)?;
        self.store_style_at(
            element,
            longhand.id(),
            vec![presentation_declaration(parsed)],
        )
    }

    /// Clear one canonical longhand's runtime override, handing it back to the
    /// cascade and reporting whether it changed.
    pub fn clear_style_at(
        &mut self,
        element: u32,
        property: UiPropertyId,
    ) -> Result<bool, UiHandleRefusal> {
        let longhand = descriptor(property).ok_or(UiHandleRefusal::NotALonghand)?;
        self.store_style_at(element, longhand.id(), Vec::new())
    }

    /// Replace what this element overrides for one longhand.
    fn store_style_at(
        &mut self,
        element: u32,
        id: UiPropertyId,
        written: Vec<Declaration>,
    ) -> Result<bool, UiHandleRefusal> {
        let stored = &mut self.nodes[element as usize].presentation;
        if stored
            .iter()
            .filter(|declaration| declaration.longhand() == Some(id))
            .eq(written.iter())
        {
            return Ok(false);
        }
        stored.retain(|declaration| declaration.longhand() != Some(id));
        stored.extend(written);
        // Restyling computes what this override actually costs from the
        // longhand's own damage; nothing here decides that.
        self.mark_dirty(element, DirtyFlags::STYLE_DIRTY);
        Ok(true)
    }

    /// Add or remove one class on a mounted element, reporting whether it
    /// changed.
    pub fn write_class_at(&mut self, element: u32, class_name: &str, enabled: bool) -> bool {
        let classes = match self.nodes[element as usize].classes.take() {
            Some(classes) => classes,
            None => self.dom.nodes[element as usize].classes.clone(),
        };
        let mut classes = classes;
        let existing = classes.iter().position(|class| class == class_name);
        let changed = match (existing, enabled) {
            (None, true) => {
                classes.push(class_name.to_owned());
                true
            }
            (Some(slot), false) => {
                classes.remove(slot);
                true
            }
            _ => false,
        };
        self.nodes[element as usize].classes = Some(classes);
        if changed {
            // Restyling computes what the rules this class matches actually
            // cost.
            self.mark_dirty(element, DirtyFlags::STYLE_DIRTY);
        }
        changed
    }

    /// One value of the element `handle` names.
    pub fn value(&self, handle: UiElementId, name: &str) -> Result<Option<&str>, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.view().value(element, name))
    }

    /// Write one value onto the element `handle` names.
    pub fn set_value(
        &mut self,
        handle: UiElementId,
        name: &str,
        value: &str,
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.set_value_at(element, name, value))
    }

    /// The text of the element `handle` names.
    pub fn read_text(&self, handle: UiElementId) -> Result<Option<String>, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.view().direct_text_content(element))
    }

    /// Replace the text of the writable text slot `handle` names.
    pub fn write_text(
        &mut self,
        handle: UiElementId,
        value: &str,
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        self.write_text_at(element, value)
    }

    /// Write one canonical longhand onto the element `handle` names.
    pub fn write_style(
        &mut self,
        handle: UiElementId,
        property: UiPropertyId,
        value: &UiStyleValue,
        arena: &[u8],
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        self.write_style_at(element, property, value, arena)
    }

    /// Clear one canonical longhand's override on the element `handle` names.
    pub fn clear_style(
        &mut self,
        handle: UiElementId,
        property: UiPropertyId,
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        self.clear_style_at(element, property)
    }

    /// Add or remove one class on the element `handle` names.
    pub fn write_class(
        &mut self,
        handle: UiElementId,
        class_name: &str,
        enabled: bool,
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.write_class_at(element, class_name, enabled))
    }

    /// Whether the element `handle` names has one custom presentation state.
    ///
    /// This is what the presentation `TryGetState` command reads: the state is
    /// the identifier `acacia_ui_style::intern_custom_state` handed out for a
    /// name, so a caller asks about exactly what `:state()` matches.
    pub fn custom_state(
        &self,
        handle: UiElementId,
        state: UiStateId,
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.custom_state_at(element, state))
    }

    /// Set or clear one custom presentation state on the element `handle`
    /// names, reporting whether it changed.
    ///
    /// This is what the presentation `TrySetState` command writes.
    pub fn write_custom_state(
        &mut self,
        handle: UiElementId,
        state: UiStateId,
        enabled: bool,
    ) -> Result<bool, UiHandleRefusal> {
        let element = self.resolve(handle)?;
        Ok(self.write_custom_state_at(element, state, enabled))
    }
}
