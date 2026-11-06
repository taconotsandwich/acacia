//! Slots: where a component holds the content its use site writes.
//!
//! `<ui-slot>` marks the place, `<ui-fill>` supplies what stands there. Neither
//! reaches the compiled document: projected content is compiled where the slot
//! stands, keeping the identity and provenance the author wrote and taking the
//! projection path of the component that holds it.

use acacia_ui_core::compiled::CompiledNodeId;

use crate::compile::component::{
    ComponentDefinition, FILL_TAG, NAME_ATTRIBUTE, SLOT_ATTRIBUTE, slot_identity, slot_named,
};
use crate::compile::{DocumentBuilder, Expansion};
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceElement, UiSourceRange};

/// The content one use site supplies for one slot.
#[derive(Clone, Debug)]
pub(crate) struct SlotFill {
    /// The slot filled, or `None` for the default slot.
    pub(crate) slot: Option<String>,
    /// The source nodes the use site wrote, in authored order.
    pub(crate) content: Vec<u32>,
}

impl DocumentBuilder<'_> {
    /// Read what one `<ui-use>` supplies for the component's slots, or `None`
    /// when it supplies content the component declares nowhere to hold.
    pub(crate) fn collect_fills(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        definition: &ComponentDefinition,
        range: UiSourceRange,
    ) -> Option<Vec<SlotFill>> {
        let Some(node) = source.node(index) else {
            return Some(Vec::new());
        };
        let mut fills: Vec<SlotFill> = Vec::new();
        let mut default: Vec<u32> = Vec::new();
        let mut rejected = false;
        for child in &node.children {
            let Some(child_node) = source.node(*child) else {
                continue;
            };
            let Some(element) = child_node.element() else {
                if child_node
                    .text()
                    .is_some_and(|text| !text.trim().is_empty())
                {
                    default.push(*child);
                }
                continue;
            };
            if element.tag != FILL_TAG {
                default.push(*child);
                continue;
            }
            let Some(slot) = self.filled_slot(element, child_node.range()) else {
                rejected = true;
                continue;
            };
            let content = child_node.children.clone();
            rejected |=
                !self.record_fill(definition, slot, content, child_node.range(), &mut fills);
        }
        if !default.is_empty() {
            rejected |= !self.record_fill(definition, None, default, range, &mut fills);
        }
        (!rejected).then_some(fills)
    }

    /// Record one slot's content, refusing a slot the component declares
    /// nowhere and a slot filled twice.
    fn record_fill(
        &mut self,
        definition: &ComponentDefinition,
        slot: Option<String>,
        content: Vec<u32>,
        range: UiSourceRange,
        fills: &mut Vec<SlotFill>,
    ) -> bool {
        if !definition.holds_slot(&slot) {
            self.error(
                range,
                UiCompileErrorKind::UnknownSlot {
                    component: definition.name.clone(),
                    name: slot,
                },
            );
            return false;
        }
        if fills.iter().any(|fill| fill.slot == slot) {
            self.error(range, UiCompileErrorKind::DuplicateFill { name: slot });
            return false;
        }
        fills.push(SlotFill { slot, content });
        true
    }

    /// Replace one `<ui-slot>` with what was projected into it, appending
    /// whatever that compiles to to `out`.
    pub(crate) fn expand_slot(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        element: &UiSourceElement,
        parent: Option<CompiledNodeId>,
        out: &mut Vec<CompiledNodeId>,
    ) {
        let Some(slot) = slot_named(element, NAME_ATTRIBUTE) else {
            return;
        };
        let filled = self
            .expansion
            .fills
            .iter()
            .find(|fill| fill.slot == slot)
            .map(|fill| fill.content.clone());
        let Some(content) = filled else {
            return self.compile_fallback(source, index, parent, out);
        };
        let Some(authored) = self.enclosing.get(self.expansion.fills_scope).cloned() else {
            return;
        };
        self.open_frame(Expansion {
            instance: self.expansion.instance,
            ..authored
        });
        for child in &content {
            self.compile_child(source, *child, parent, &content, out);
        }
        self.close_frame();
    }

    /// Compile what a slot holds when its use site filled nothing.
    fn compile_fallback(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        parent: Option<CompiledNodeId>,
        out: &mut Vec<CompiledNodeId>,
    ) {
        let Some(node) = source.node(index) else {
            return;
        };
        let children = node.children.clone();
        for child in &children {
            self.compile_child(source, *child, parent, &children, out);
        }
    }

    /// The slot one `<ui-fill>` supplies, reporting a name that is no
    /// identity: a fill is read once per use site, so this is its only check.
    fn filled_slot(
        &mut self,
        element: &UiSourceElement,
        range: UiSourceRange,
    ) -> Option<Option<String>> {
        let named = slot_identity(element, SLOT_ATTRIBUTE, range, &mut self.pending);
        self.drain_pending();
        named
    }
}
