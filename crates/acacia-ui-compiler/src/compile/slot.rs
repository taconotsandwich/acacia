//! Slots: where a component holds the content its use site writes.

use uuid::Uuid;

use crate::compile::component::{ComponentDefinition, NAME_ATTRIBUTE, SLOT_ATTRIBUTE, slot_identity, slot_named};
use crate::compile::{DocumentBuilder, Expansion};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceElement, UISourceRange};

#[derive(Clone, Debug)]
pub(crate) struct SlotFill {
    pub(crate) slot: Option<String>,
    pub(crate) content: Vec<u32>,
}

impl DocumentBuilder<'_> {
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

    pub(crate) fn expand_slot(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        element: &UISourceElement,
        parent: Option<Uuid>,
        out: &mut Vec<Uuid>,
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
        let holder_instance = self.expansion.instance;
        let holder_source_path = self.expansion.source_path.clone();
        let holder_emitted_root = self.expansion.has_emitted_root;
        let holder_seq = self.expansion.local_seq;
        self.open_frame(Expansion {
            instance: holder_instance,
            source_path: holder_source_path,
            has_emitted_root: holder_emitted_root,
            local_seq: holder_seq,
            ..authored
        });
        for child in &content {
            self.compile_child(source, *child, parent, out);
        }
        let next_emitted_root = self.expansion.has_emitted_root;
        let next_seq = self.expansion.local_seq;
        self.close_frame();
        self.expansion.has_emitted_root = next_emitted_root;
        self.expansion.local_seq = next_seq;
    }

    fn compile_fallback(&mut self, source: &UISourceDocument, index: u32, parent: Option<Uuid>, out: &mut Vec<Uuid>) {
        let Some(node) = source.node(index) else {
            return;
        };
        let children = node.children.clone();
        for child in &children {
            self.compile_child(source, *child, parent, out);
        }
    }

    fn filled_slot(&mut self, element: &UISourceElement, range: UISourceRange) -> Option<Option<String>> {
        let named = slot_identity(element, SLOT_ATTRIBUTE, range, &mut self.pending);
        self.drain_pending();
        named
    }
}
