//! The collection half of a mounted document.
//!
//! An item template lives as a detached ECS prototype subtree (never parented
//! under the document root or canvas, and without derived runtime components).
//! A mounted instance clones that prototype via
//! [`World::clone_entity_recursive`] for each projected record, using the
//! template's pre-order offsets for bindings and writable text slots.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use acacia_ui_core::node_document::{UIBindingKind, UIBindingTarget, UIItemSource, UINodeDocument, writable_text_slot};
use uuid::Uuid;

use super::spawn_node_subtree_prototype;
use crate::components::{UIElement, UIText};
use crate::ecs_dom::{collect_pre_order, ui_children};

/// One element offset inside an item template whose text may be replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UITemplateTextSlot {
    /// The element offset inside the template prototype.
    pub element: u32,
    /// The authored text child offset, or `None` when authored empty.
    pub text: Option<u32>,
}

/// One item template a collection projects.
#[derive(Clone)]
pub struct UIItemTemplate {
    /// Root entity of the detached ECS prototype subtree.
    pub root: Entity,
    /// Authored node UUIDs in prototype pre-order.
    pub node_ids: Vec<Uuid>,
    /// Every binding inside it, over that prototype tree's own offsets.
    pub bindings: Vec<UIItemBinding>,
    /// Every element of it whose text a projection may write.
    pub text_slots: Vec<UITemplateTextSlot>,
}

impl UIItemTemplate {
    /// The writable text slot of `element` within this template.
    pub fn text_slot(&self, element: u32) -> Option<UITemplateTextSlot> {
        self.text_slots.iter().find(|slot| slot.element == element).copied()
    }
}

/// One binding inside an item template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIItemBinding {
    /// The element offset inside the template's own prototype tree.
    pub element: u32,
    /// The typed property or inline custom property target it drives.
    pub target: UIBindingTarget,
    /// Where its value comes from.
    pub source: UIItemSource,
    /// Whether to negate the Boolean item value before driving `target`.
    pub inverted: bool,
}

/// One element entity that projects a collection.
#[derive(Clone, Debug, PartialEq)]
pub struct UICollectionView {
    /// The mounted element entity the records are projected into.
    pub element: Entity,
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
    pub kind: UIBindingKind,
}

/// Derive writable text slots across a detached prototype subtree.
fn derived_text_slots(world: &World, root: Entity) -> Vec<UITemplateTextSlot> {
    let entities = collect_pre_order(world, root);
    let offset_of: HashMap<Entity, u32> = entities
        .iter()
        .enumerate()
        .map(|(index, &entity)| (entity, index as u32))
        .collect();
    entities
        .iter()
        .enumerate()
        .filter(|(_, entity)| world.get::<UIElement>(**entity).is_some())
        .filter_map(|(offset, &entity)| {
            let children = ui_children(world, entity).into_iter().filter_map(|child| {
                let child_offset = *offset_of.get(&child)?;
                Some((child_offset, world.get::<UIText>(child).is_some()))
            });
            writable_text_slot(children).map(|text| UITemplateTextSlot {
                element: offset as u32,
                text,
            })
        })
        .collect()
}

/// Spawn every item template `document` declares as a detached ECS prototype
/// subtree.
pub fn item_templates(
    world: &mut World,
    canvas: Entity,
    document: &UINodeDocument,
    base: Option<&str>,
) -> Vec<UIItemTemplate> {
    document
        .item_templates
        .iter()
        .enumerate()
        .map(|(index, template)| {
            let (root, node_ids, offsets) = spawn_node_subtree_prototype(world, canvas, document, template.root, base);
            let bindings = document
                .item_bindings
                .iter()
                .filter(|binding| binding.template == index as u32)
                .filter_map(|binding| {
                    Some(UIItemBinding {
                        element: offsets.get(&binding.element).copied()?,
                        target: binding.target,
                        source: binding.source,
                        inverted: binding.inverted,
                    })
                })
                .collect();
            let text_slots = derived_text_slots(world, root);
            UIItemTemplate {
                root,
                node_ids,
                text_slots,
                bindings,
            }
        })
        .collect()
}
