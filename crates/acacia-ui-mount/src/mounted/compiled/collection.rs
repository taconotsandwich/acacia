//! The collection half of a mounted document.
//!
//! An item template reaches the runtime as a tree of its own rather than as
//! part of the document's: a mounted instance copies it once per record, so
//! what it needs is a self-contained subgraph with its own node indices, its
//! own bindings and its own text slots. Translating it here is the same
//! copying the document itself goes through, done from a second root.

use acacia_ui_api::{UICollectionFieldId, UICollectionId};

use acacia_ui_core::compiled::{CompiledBindingKind, CompiledBindingTarget, CompiledItemSource, CompiledUIDocument};
use acacia_ui_core::dom::{DomNode, DomTree};

use super::{UITextSlot, derived_text_slots, push_compiled_node};

/// One item template a collection projects.
#[derive(Clone)]
pub struct UIItemTemplate {
    /// The template's own tree, rooted at index zero.
    pub dom: DomTree,
    pub compiled_nodes: Vec<acacia_ui_core::compiled::CompiledNodeId>,
    /// Every binding inside it, over that tree's own indices.
    pub bindings: Vec<UIItemBinding>,
    /// Every element of it whose text a projection may write.
    pub text_slots: Vec<UITextSlot>,
}

impl UIItemTemplate {
    /// The writable text slot of `element` within this template.
    pub fn text_slot(&self, element: u32) -> Option<UITextSlot> {
        self.text_slots.iter().find(|slot| slot.element == element).copied()
    }
}

/// One binding inside an item template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIItemBinding {
    /// The element inside the template's own tree.
    pub element: u32,
    /// The typed property or inline custom property target it drives.
    pub target: CompiledBindingTarget,
    /// Where its value comes from.
    pub source: CompiledItemSource,
    /// Whether to negate the Boolean item value before driving `target`.
    pub inverted: bool,
}

/// One element that projects a collection.
#[derive(Clone, Debug, PartialEq)]
pub struct UICollectionView {
    /// The mounted element the records are projected into.
    pub element: u32,
    /// The identity the collection's name derives.
    pub collection: UICollectionId,
    /// The authored collection name.
    pub name: String,
    /// Which of the document's templates each record is projected through.
    pub template: u32,
    /// Overscan count for virtualized views, or `None` for eager collections.
    pub overscan: Option<u32>,
}

/// One record field the document's templates read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UICollectionField {
    /// The identity the field's name derives.
    pub id: UICollectionFieldId,
    /// The authored field name.
    pub name: String,
    /// The kind every binding that reads it agrees it carries.
    pub kind: CompiledBindingKind,
}

/// Every item template `compiled` declares, as trees of their own.
pub fn item_templates(compiled: &CompiledUIDocument, base: Option<&str>) -> Vec<UIItemTemplate> {
    compiled
        .item_templates()
        .iter()
        .enumerate()
        .map(|(index, template)| {
            let mut nodes: Vec<DomNode> = Vec::new();
            let mut mounted = vec![None; compiled.nodes().len()];
            push_compiled_node(compiled, template.root, None, &mut nodes, &mut mounted, base);
            let dom = DomTree::from_nodes(nodes, 0);
            let bindings = compiled
                .item_bindings()
                .iter()
                .filter(|binding| binding.template == index as u32)
                .filter_map(|binding| {
                    Some(UIItemBinding {
                        element: mounted.get(binding.element.value() as usize).copied()??,
                        target: binding.target,
                        source: binding.source,
                        inverted: binding.inverted,
                    })
                })
                .collect();
            UIItemTemplate {
                compiled_nodes: super::compiled_identities(&mounted, dom.nodes.len()),
                text_slots: derived_text_slots(&dom),
                dom,
                bindings,
            }
        })
        .collect()
}
