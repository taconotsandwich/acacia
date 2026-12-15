//! Slots: where a component holds the content its use site writes.
//!
//! `<slot>` marks the place, and direct children carrying `slot="name"` (or
//! lacking `slot` for the default slot) supply what stands there. Neither
//! reaches the compiled document: projected content is compiled where the slot
//! stands, keeping the identity and provenance the author wrote and taking the
//! projection path of the component that holds it.

use acacia_ui_core::compiled::CompiledNodeId;

use crate::compile::component::{ComponentDefinition, NAME_ATTRIBUTE, SLOT_ATTRIBUTE, slot_identity, slot_named};
use crate::compile::{DocumentBuilder, Expansion};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceElement, UISourceRange};

/// The content one use site supplies for one slot.
#[derive(Clone, Debug)]
pub(crate) struct SlotFill {
    /// The slot filled, or `None` for the default slot.
    pub(crate) slot: Option<String>,
    /// The source nodes the use site wrote, in authored order.
    pub(crate) content: Vec<u32>,
}

impl DocumentBuilder<'_> {
    /// Read what one component use site supplies for the component's slots, or `None`
    /// when it supplies content the component declares nowhere to hold.
    pub(crate) fn collect_fills(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        definition: &ComponentDefinition,
        range: UISourceRange,
    ) -> Option<Vec<SlotFill>> {
        let Some(node) = source.node(index) else {
            return Some(Vec::new());
        };
        let mut fills: Vec<SlotFill> = Vec::new();
        let mut default: Vec<u32> = Vec::new();
        let mut rejected = false;
        let mut default_filled = false;
        for child in &node.children {
            let Some(child_node) = source.node(*child) else {
                continue;
            };
            let Some(element) = child_node.element() else {
                default_filled |= child_node
                    .text()
                    .is_some_and(|text| !text.bytes().all(|byte| byte.is_ascii_whitespace()));
                default.push(*child);
                continue;
            };
            if element.attribute(SLOT_ATTRIBUTE).is_none() {
                default_filled = true;
                default.push(*child);
                continue;
            }
            let Some(slot) = self.filled_slot(element, child_node.range()) else {
                rejected = true;
                continue;
            };
            rejected |= !self.record_fill(definition, slot, vec![*child], child_node.range(), &mut fills);
        }
        if default_filled {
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
        range: UISourceRange,
        fills: &mut Vec<SlotFill>,
    ) -> bool {
        if !definition.holds_slot(&slot) {
            self.error(
                range,
                UICompileErrorKind::UnknownSlot {
                    component: definition.name.clone(),
                    name: slot,
                },
            );
            return false;
        }
        if fills.iter().any(|fill| fill.slot == slot) {
            self.error(range, UICompileErrorKind::DuplicateFill { name: slot });
            return false;
        }
        fills.push(SlotFill { slot, content });
        true
    }

    /// Replace one `<slot>` with what was projected into it, appending
    /// whatever that compiles to to `out`.
    pub(crate) fn expand_slot(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        element: &UISourceElement,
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
            self.compile_child(source, *child, parent, out);
        }
        self.close_frame();
    }

    /// Compile what a slot holds when its use site filled nothing.
    fn compile_fallback(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        parent: Option<CompiledNodeId>,
        out: &mut Vec<CompiledNodeId>,
    ) {
        let Some(node) = source.node(index) else {
            return;
        };
        let children = node.children.clone();
        for child in &children {
            self.compile_child(source, *child, parent, out);
        }
    }

    /// The slot one direct child carrying `slot="..."` supplies, reporting a
    /// name that is no identity: a fill is read once per use site, so this is
    /// its only check.
    fn filled_slot(&mut self, element: &UISourceElement, range: UISourceRange) -> Option<Option<String>> {
        let named = slot_identity(element, SLOT_ATTRIBUTE, range, &mut self.pending);
        self.drain_pending();
        named
    }
}
