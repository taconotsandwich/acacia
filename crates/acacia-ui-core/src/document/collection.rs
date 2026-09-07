//! The collection half of a mounted document.
//!
//! An item template reaches the runtime as a tree of its own rather than as
//! part of the document's: a mounted instance copies it once per record, so
//! what it needs is a self-contained subgraph with its own node indices, its
//! own bindings and its own text slots. Translating it here is the same
//! copying the document itself goes through, done from a second root.

use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};

use crate::compiled::{
    CompiledBindingKind, CompiledBindingTarget, CompiledItemSource, CompiledUiDocument,
};
use crate::dom::{DomNode, DomTree};

use super::{derived_text_slots, push_compiled_node, UiTextSlot};

/// One item template a collection projects.
#[derive(Clone)]
pub struct UiItemTemplate {
    /// The name `data-item-template` names it by.
    pub name: String,
    /// The template's own tree, rooted at index zero.
    pub dom: DomTree,
    /// Every binding inside it, over that tree's own indices.
    pub bindings: Vec<UiItemBinding>,
    /// Every element of it whose text a projection may write.
    pub text_slots: Vec<UiTextSlot>,
}

impl UiItemTemplate {
    /// The writable text slot of `element` within this template.
    pub fn text_slot(&self, element: u32) -> Option<UiTextSlot> {
        self.text_slots
            .iter()
            .find(|slot| slot.element == element)
            .copied()
    }
}

/// One binding inside an item template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiItemBinding {
    /// The element inside the template's own tree.
    pub element: u32,
    /// The typed target it drives.
    pub target: CompiledBindingTarget,
    /// Where its value comes from.
    pub source: CompiledItemSource,
}

/// One element that projects a collection.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCollectionView {
    /// The mounted element the records are projected into.
    pub element: u32,
    /// The identity the collection's name derives.
    pub collection: UiCollectionId,
    /// The authored collection name.
    pub name: String,
    /// Which of the document's templates each record is projected through.
    pub template: u32,
    /// The compiled row extent and overscan policy.
    pub layout: Option<crate::compiled::collection::CompiledListLayout>,
}

/// One record field the document's templates read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCollectionField {
    /// The identity the field's name derives.
    pub id: UiCollectionFieldId,
    /// The authored field name.
    pub name: String,
    /// The kind every binding that reads it agrees it carries.
    pub kind: CompiledBindingKind,
}

/// Every item template `compiled` declares, as trees of their own.
pub(super) fn item_templates(compiled: &CompiledUiDocument) -> Vec<UiItemTemplate> {
    compiled
        .item_templates()
        .iter()
        .enumerate()
        .map(|(index, template)| {
            let mut nodes: Vec<DomNode> = Vec::new();
            let mut mounted = vec![None; compiled.nodes().len()];
            push_compiled_node(compiled, template.root, None, &mut nodes, &mut mounted);
            let dom = DomTree { nodes, root: 0 };
            let bindings = compiled
                .item_bindings()
                .iter()
                .filter(|binding| binding.template == index as u32)
                .filter_map(|binding| {
                    Some(UiItemBinding {
                        element: mounted.get(binding.element.index() as usize).copied()??,
                        target: binding.target,
                        source: binding.source,
                    })
                })
                .collect();
            UiItemTemplate {
                name: compiled.string(template.name).to_owned(),
                text_slots: derived_text_slots(&dom),
                dom,
                bindings,
            }
        })
        .collect()
}
