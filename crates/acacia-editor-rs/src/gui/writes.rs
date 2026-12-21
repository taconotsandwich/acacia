//! DOM writes for editor windows, overlays, settings pages, and inspectors
//! running on the editor session thread.
//!
//! Writes are validated locally and recorded as typed [`EditorDomOp`] entries
//! for the main thread to apply before the next UI layout pass.

use acacia_core::Entity;
use acacia_ui_api::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord,
    UIScrollAlignment, UIStateId, UITextRange, UIValue,
};

use super::{Document, EditorDomError, entity_to_wire};
use crate::native::{EditorDomOp, EditorDrawItem, PresentationOperation};

fn validate_value(value: &UIValue) -> Result<(), EditorDomError> {
    match value {
        UIValue::Number(v) if !v.is_finite() => Err(EditorDomError::NonFiniteNumber),
        UIValue::Color(c) if c.iter().any(|v| !v.is_finite()) => Err(EditorDomError::NonFiniteNumber),
        UIValue::Vec2(v) if v.iter().any(|x| !x.is_finite()) => Err(EditorDomError::NonFiniteNumber),
        UIValue::Vec3(v) if v.iter().any(|x| !x.is_finite()) => Err(EditorDomError::NonFiniteNumber),
        UIValue::Vec4(v) if v.iter().any(|x| !x.is_finite()) => Err(EditorDomError::NonFiniteNumber),
        _ => Ok(()),
    }
}

fn validate_record(record: &UICollectionRecord) -> Result<(), EditorDomError> {
    for field in &record.fields {
        validate_value(&field.value)?;
    }
    Ok(())
}

fn validate_change(change: &UICollectionChange) -> Result<(), EditorDomError> {
    match change {
        UICollectionChange::Insert { record, .. } => validate_record(record),
        UICollectionChange::Update { fields, .. } => {
            for field in fields {
                validate_value(&field.value)?;
            }
            Ok(())
        }
        UICollectionChange::Move { .. } | UICollectionChange::Remove(_) | UICollectionChange::Clear => Ok(()),
    }
}

impl Document {
    /// Intern a custom CSS state name for `:state(...)` matching.
    pub fn resolve_state(&self, name: &str) -> Result<UIStateId, EditorDomError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(EditorDomError::EmptyStateName);
        }
        let raw: Option<u32> = serde_json::from_value(self.reach(PresentationOperation::ResolveState {
            name: trimmed.to_owned(),
        })?)
        .map_err(EditorDomError::DecodeResponse)?;
        raw.filter(|&id| id != 0)
            .map(UIStateId::new)
            .ok_or(EditorDomError::UnresolvedState)
    }

    /// Write the binding slot derived from authored name `binding`.
    pub fn set_binding(&self, binding: &str, value: impl Into<UIValue>) -> Result<bool, EditorDomError> {
        let value = value.into();
        validate_value(&value)?;
        if !self.is_mounted()? {
            return Ok(false);
        }
        self.apply(EditorDomOp::SetBinding {
            canvas: self.canvas_bits(),
            binding: UIBindingId::from_name(binding),
            value,
        })
    }

    /// Write a transactional batch of binding slots.
    pub fn apply_bindings(&self, writes: &[UIBindingWrite]) -> Result<bool, EditorDomError> {
        for write in writes {
            validate_value(&write.value)?;
        }
        if !self.is_mounted()? {
            return Ok(false);
        }
        self.apply(EditorDomOp::ApplyBindings {
            canvas: self.canvas_bits(),
            writes: writes.to_vec(),
        })
    }

    /// Replace all records in the collection derived from authored name `collection`.
    pub fn replace_collection(&self, collection: &str, records: &[UICollectionRecord]) -> Result<bool, EditorDomError> {
        for record in records {
            validate_record(record)?;
        }
        if !self.is_mounted()? {
            return Ok(false);
        }
        self.apply(EditorDomOp::ReplaceCollection {
            canvas: self.canvas_bits(),
            collection: UICollectionId::from_name(collection),
            records: records.to_vec(),
        })
    }

    /// Apply incremental changes to the collection derived from `collection`.
    pub fn apply_collection_diff(
        &self,
        collection: &str,
        changes: &[UICollectionChange],
    ) -> Result<bool, EditorDomError> {
        for change in changes {
            validate_change(change)?;
        }
        if !self.is_mounted()? {
            return Ok(false);
        }
        self.apply(EditorDomOp::ApplyCollectionDiff {
            canvas: self.canvas_bits(),
            collection: UICollectionId::from_name(collection),
            changes: changes.to_vec(),
        })
    }
}

/// Thin DOM element handle scoped to an editor [`Document`].
#[derive(Clone)]
pub struct Element {
    doc: Document,
    entity: Entity,
}

impl Element {
    pub(crate) fn new(doc: Document, entity: Entity) -> Self {
        Self { doc, entity }
    }

    /// Underlying ECS entity representing this DOM element.
    pub const fn entity(&self) -> Entity {
        self.entity
    }

    fn bits(&self) -> (u64, u64) {
        (self.doc.canvas_bits(), entity_to_wire(self.entity))
    }

    /// Live CSS class token list for this element.
    pub fn class_list(&self) -> DomTokenList {
        DomTokenList { element: self.clone() }
    }

    /// Live inline CSS declaration block for this element.
    pub fn style(&self) -> CssStyleDeclaration {
        CssStyleDeclaration { element: self.clone() }
    }

    /// Replace the text content of this element.
    pub fn set_text_content(&self, text: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetTextContent {
            canvas,
            element,
            text: text.to_owned(),
        })
    }

    /// Write attribute `name` to `value`.
    pub fn set_attribute(&self, name: &str, value: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetAttribute {
            canvas,
            element,
            name: name.to_owned(),
            value: value.to_owned(),
        })
    }

    /// Remove attribute `name`.
    pub fn remove_attribute(&self, name: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::RemoveAttribute {
            canvas,
            element,
            name: name.to_owned(),
        })
    }

    /// Set or clear the HTML `hidden` attribute.
    pub fn set_hidden(&self, value: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetHidden { canvas, element, value })
    }

    /// Set whether this control is enabled.
    pub fn set_enabled(&self, value: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetEnabled { canvas, element, value })
    }

    /// Set whether this control is disabled.
    pub fn set_disabled(&self, value: bool) -> Result<bool, EditorDomError> {
        self.set_enabled(!value)
    }

    /// Write string control value.
    pub fn set_value(&self, value: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetValue {
            canvas,
            element,
            value: value.to_owned(),
        })
    }

    /// Write numeric control value (for sliders, progress bars, or split views).
    pub fn set_number(&self, value: f64) -> Result<bool, EditorDomError> {
        if !value.is_finite() {
            return Err(EditorDomError::NonFiniteNumber);
        }
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetNumber { canvas, element, value })
    }

    /// Write or clear HTML `valueAsNumber`.
    pub fn set_value_as_number(&self, value: Option<f64>) -> Result<bool, EditorDomError> {
        if let Some(v) = value
            && !v.is_finite()
        {
            return Err(EditorDomError::NonFiniteNumber);
        }
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetValueAsNumber { canvas, element, value })
    }

    /// Set checked state on a two-state control.
    pub fn set_checked(&self, value: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetChecked { canvas, element, value })
    }

    /// Set or clear `readonly`.
    pub fn set_read_only(&self, value: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetReadOnly { canvas, element, value })
    }

    /// Write `inputmode`.
    pub fn set_input_mode(&self, value: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetInputMode {
            canvas,
            element,
            value: value.to_owned(),
        })
    }

    /// Set expanded state (`<details>` or `aria-expanded`).
    pub fn set_expanded(&self, value: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetExpanded { canvas, element, value })
    }

    /// Set or clear selected index.
    pub fn set_selected_index(&self, index: Option<i64>) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetSelectedIndex { canvas, element, index })
    }

    /// Set or clear single selected key.
    pub fn set_selected_key(&self, key: Option<UICollectionKey>) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetSelectedKey { canvas, element, key })
    }

    /// Replace selected keys on a multi-select or collection view.
    pub fn set_selected_keys(&self, keys: Vec<UICollectionKey>) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetSelectedKeys { canvas, element, keys })
    }

    /// Set text selection `(anchor, focus)` UTF-8 byte offsets.
    pub fn set_text_selection(&self, anchor: u32, focus: u32) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetTextSelection {
            canvas,
            element,
            anchor,
            focus,
        })
    }

    /// Replace the current text selection with `text`.
    pub fn replace_selection(&self, text: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::ReplaceSelection {
            canvas,
            element,
            text: text.to_owned(),
        })
    }

    /// Replace styled text ranges on this element.
    pub fn set_text_ranges(&self, ranges: Vec<UITextRange>) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetTextRanges {
            canvas,
            element,
            ranges,
        })
    }

    /// Expand or collapse tree branch `key`.
    pub fn set_tree_expanded(&self, key: UICollectionKey, expanded: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetTreeExpanded {
            canvas,
            element,
            key,
            expanded,
        })
    }

    /// Set or clear custom CSS state `:state(name)`.
    pub fn set_state(&self, name: &str, enabled: bool) -> Result<bool, EditorDomError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(EditorDomError::EmptyStateName);
        }
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetState {
            canvas,
            element,
            name: trimmed.to_owned(),
            enabled,
        })
    }

    /// Set scroll offset `(x, y)` in logical pixels.
    pub fn set_scroll_offset(&self, offset: [f32; 2]) -> Result<bool, EditorDomError> {
        if !offset[0].is_finite() || !offset[1].is_finite() {
            return Err(EditorDomError::NonFiniteNumber);
        }
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::SetScrollOffset {
            canvas,
            element,
            offset,
        })
    }

    /// Move keyboard focus to this element.
    pub fn focus(&self) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::Focus { canvas, element })
    }

    /// Remove keyboard focus if this element currently holds it.
    pub fn blur(&self) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::Blur { canvas, element })
    }

    /// Open this `<dialog>` element modally.
    pub fn show_modal(&self) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::ShowModal { canvas, element })
    }

    /// Close this `<dialog>` or popover element.
    pub fn close(&self) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::Close { canvas, element })
    }

    /// Show this popover element.
    pub fn show_popover(&self) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::ShowPopover { canvas, element })
    }

    /// Hide this popover element.
    pub fn hide_popover(&self) -> Result<bool, EditorDomError> {
        self.close()
    }

    /// Toggle this popover element open or closed.
    pub fn toggle_popover(&self, force: Option<bool>) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::TogglePopover { canvas, element, force })
    }

    /// Scroll this element into view inside its scroll ancestors.
    pub fn scroll_into_view(
        &self,
        block: UIScrollAlignment,
        inline: UIScrollAlignment,
    ) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::ScrollIntoView {
            canvas,
            element,
            block,
            inline,
        })
    }

    /// Replace the draw list of a `<canvas>` element.
    #[doc(hidden)]
    pub fn replace_draw_list(&self, items: Vec<EditorDrawItem>) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.bits();
        self.doc.apply(EditorDomOp::ReplaceDrawList { canvas, element, items })
    }
}

/// Live CSS class token list for an editor [`Element`].
#[derive(Clone)]
pub struct DomTokenList {
    element: Element,
}

impl DomTokenList {
    /// Add CSS class `token`.
    pub fn add(&self, token: &str) -> Result<bool, EditorDomError> {
        self.set(token, true)
    }

    /// Remove CSS class `token`.
    pub fn remove(&self, token: &str) -> Result<bool, EditorDomError> {
        self.set(token, false)
    }

    /// Add or remove CSS class `token`.
    pub fn set(&self, token: &str, enabled: bool) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.element.bits();
        self.element.doc.apply(EditorDomOp::SetClass {
            canvas,
            element,
            token: token.to_owned(),
            enabled,
        })
    }

    /// Replace `old_token` with `new_token` when present.
    pub fn replace(&self, old_token: &str, new_token: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.element.bits();
        self.element.doc.apply(EditorDomOp::ReplaceClass {
            canvas,
            element,
            old_token: old_token.to_owned(),
            new_token: new_token.to_owned(),
        })
    }
}

/// Live inline CSS declaration block for an editor [`Element`].
#[derive(Clone)]
pub struct CssStyleDeclaration {
    element: Element,
}

impl CssStyleDeclaration {
    /// Set inline CSS property `property` to `value` (empty removes it).
    pub fn set_property(&self, property: &str, value: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.element.bits();
        self.element.doc.apply(EditorDomOp::SetStyleProperty {
            canvas,
            element,
            property: property.to_owned(),
            value: value.to_owned(),
        })
    }

    /// Remove inline CSS property `property`.
    pub fn remove_property(&self, property: &str) -> Result<bool, EditorDomError> {
        let (canvas, element) = self.element.bits();
        self.element.doc.apply(EditorDomOp::RemoveStyleProperty {
            canvas,
            element,
            property: property.to_owned(),
        })
    }
}
