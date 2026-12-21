use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId};
use acacia_ui_core::node_document::{UIBindingKind, UIBindingTarget, UINodeDocument, UINodeKind};
use acacia_ui_style::Stylesheet;
use uuid::Uuid;

mod collection;
mod table;
pub use collection::{UICollectionField, UICollectionView, UIItemBinding, UIItemTemplate, UITemplateTextSlot};
pub use table::{UITable, UITableColumn};

use crate::components::{
    UIElement, UIText, register_ui_element_components, spawn_ui_element, spawn_ui_element_prototype, spawn_ui_text,
    spawn_ui_text_prototype,
};

pub(crate) struct MountSeed {
    pub root: Entity,
    pub authored_nodes: Vec<Entity>,
    pub authored_children: HashMap<Entity, Vec<Entity>>,
    /// The document's inline styles laid out as `MountedUIInstance::stylesheets`
    /// holds them, with an empty sheet at each link's place.
    pub stylesheets: Vec<Stylesheet>,
    pub text_slots: Vec<UITextSlot>,
    pub binding_slots: Vec<UIBindingSlot>,
    pub bindings: Vec<UIBinding>,
    pub item_templates: Vec<UIItemTemplate>,
    pub collection_views: Vec<UICollectionView>,
    pub tables: Vec<UITable>,
    /// Every record field the templates read, in the order first read.
    pub collection_fields: Vec<UICollectionField>,
}

/// One element of a mounted document whose text may be replaced.
///
/// Text slots are mapped onto the spawned ECS element/text entities.
/// Mixed content has no writable slot, so text writes preserve authored children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UITextSlot {
    /// The element entity that owns the slot.
    pub element: Entity,
    /// The authored text entity the slot writes, or `None` when the element
    /// was authored empty.
    pub text: Option<Entity>,
}

/// One named binding slot a mounted document declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIBindingSlot {
    /// The identity derived from the slot's name.
    pub id: UIBindingId,
    /// The authored binding name.
    pub name: String,
    /// The kind of value the slot carries.
    pub kind: UIBindingKind,
}

/// One mounted element entity a binding slot drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIBinding {
    /// The mounted element entity carrying the binding.
    pub element: Entity,
    /// The typed property or inline custom property target the binding drives.
    pub target: UIBindingTarget,
    /// Which of the document's binding slots supplies the value.
    pub slot: u32,
    /// Whether to negate the Boolean slot value before driving `target`.
    pub inverted: bool,
}

impl MountSeed {
    /// Spawn the authored ECS element and text entities under `canvas` and
    /// derive the initial mounted tables from `document`.
    pub(crate) fn spawn_from_node_document(
        world: &mut World,
        canvas: Entity,
        document: &UINodeDocument,
        document_key: Option<&str>,
    ) -> Self {
        register_ui_element_components(world);
        let base = super::resolve_urls::base_of(document_key);
        let SpawnedTree {
            root,
            authored_nodes,
            authored_children,
            mounted,
        } = spawn_node_document_tree(world, canvas, document, base);
        let mounted_entity = |id: Uuid| mounted.get(&id).copied();
        let collection_views: Vec<UICollectionView> = document
            .collection_views
            .iter()
            .filter_map(|view| {
                Some(UICollectionView {
                    element: mounted_entity(view.element)?,
                    collection: view.collection,
                    overscan: view.overscan,
                    name: view.name.clone(),
                    template: view.template,
                })
            })
            .collect();
        let view_children = collection_views
            .iter()
            .map(|view| {
                (
                    view.element,
                    authored_children.get(&view.element).cloned().unwrap_or_default(),
                )
            })
            .collect();
        let item_templates = collection::item_templates(world, canvas, document, base);
        Self {
            root,
            authored_nodes,
            authored_children: view_children,
            text_slots: document
                .text_slots()
                .iter()
                .filter_map(|slot| {
                    Some(UITextSlot {
                        element: mounted_entity(slot.element)?,
                        text: match slot.text {
                            Some(text) => Some(mounted_entity(text)?),
                            None => None,
                        },
                    })
                })
                .collect(),
            binding_slots: document
                .binding_slots
                .iter()
                .map(|slot| UIBindingSlot {
                    id: slot.id,
                    name: slot.name.clone(),
                    kind: slot.kind,
                })
                .collect(),
            bindings: document
                .bindings
                .iter()
                .filter_map(|binding| {
                    Some(UIBinding {
                        element: mounted_entity(binding.element)?,
                        target: binding.target,
                        slot: binding.slot,
                        inverted: binding.inverted,
                    })
                })
                .collect(),
            tables: table::tables(document, &mounted, &item_templates),
            item_templates,
            collection_views,
            collection_fields: document
                .collection_fields
                .iter()
                .map(|field| UICollectionField {
                    id: field.id,
                    name: field.name.clone(),
                    kind: field.kind,
                })
                .collect(),
            stylesheets: node_document_stylesheets(document, base),
        }
    }
}

impl super::MountedUIInstance {
    /// The writable text slot of `element`, or `None` when its content is not
    /// a slot a consumer may replace.
    pub fn text_slot(&self, element: Entity) -> Option<UITextSlot> {
        self.text_slots.iter().find(|slot| slot.element == element).copied()
    }

    /// The binding slot `id` names, and where it stands in the slot table.
    pub fn binding_slot(&self, id: UIBindingId) -> Option<(u32, &UIBindingSlot)> {
        self.binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| (index as u32, &self.binding_slots[index]))
    }

    /// The item template at `index`.
    pub(crate) fn item_template(&self, index: u32) -> Option<&UIItemTemplate> {
        self.item_templates.get(index as usize)
    }

    /// The record field `id` names, when a template reads one.
    pub(crate) fn collection_field(&self, id: UICollectionFieldId) -> Option<&UICollectionField> {
        self.collection_fields.iter().find(|field| field.id == id)
    }

    /// Every element that projects the collection `id`, in document order.
    pub(crate) fn collection_views_of(&self, id: UICollectionId) -> impl Iterator<Item = &UICollectionView> {
        self.collection_views.iter().filter(move |view| view.collection == id)
    }

    /// Whether this document projects the collection `id` anywhere.
    pub fn declares_collection(&self, id: UICollectionId) -> bool {
        self.collection_views_of(id).next().is_some()
    }

    /// Every element the slot at `slot` drives, in document order.
    pub fn bindings_of(&self, slot: u32) -> impl Iterator<Item = &UIBinding> {
        self.bound_elements.iter().filter(move |binding| binding.slot == slot)
    }
}

/// Build an authored template prototype ECS subtree rooted at a detached entity
/// (neither parented under the document root nor carrying derived runtime
/// components).
pub(super) fn spawn_node_subtree_prototype(
    world: &mut World,
    canvas: Entity,
    document: &UINodeDocument,
    root_id: Uuid,
    base: Option<&str>,
) -> (Entity, Vec<Uuid>, HashMap<Uuid, u32>) {
    let mut node_ids: Vec<Uuid> = Vec::new();
    let mut offsets: HashMap<Uuid, u32> = HashMap::new();
    let mut entities: Vec<Entity> = Vec::new();
    let mut pending: Vec<(Uuid, Option<Entity>)> = vec![(root_id, None)];
    let mut root_entity = Entity::PLACEHOLDER;

    while let Some((id, parent)) = pending.pop() {
        let offset = node_ids.len() as u32;
        let node = document.node(id).expect("validated UI node");
        let entity = match &node.kind {
            UINodeKind::Text(text) => spawn_ui_text_prototype(world, UIText::new(canvas, text.as_str(), Some(id))),
            UINodeKind::Element(element) => {
                let mut ui_el = UIElement::new(canvas, element.tag.as_str());
                ui_el.id = element.dom_id.clone();
                ui_el.authored_classes = element.classes.clone();
                ui_el.local_id = element.local_id.clone();
                ui_el.authored_attributes = element.attributes.clone();
                ui_el.authored_inline_style = element.inline_declarations();
                if let Some(base) = base {
                    super::resolve_urls::resolve_declarations(&mut ui_el.authored_inline_style, base);
                    for (name, value) in &mut ui_el.authored_attributes {
                        if super::resolve_urls::is_resource_attribute(&ui_el.tag, name) {
                            *value = super::resolve_urls::resolve(base, value);
                        }
                    }
                }
                ui_el.is_select_picker = element.is_select_picker;
                ui_el.node_id = Some(id);
                spawn_ui_element_prototype(world, ui_el)
            }
        };
        if let Some(inst) = &node.instance {
            let instance_root = offsets
                .get(&inst.instance_root)
                .and_then(|&idx| entities.get(idx as usize).copied())
                .unwrap_or(entity);
            world.insert(
                entity,
                acacia_node::NodeInstanceSource {
                    asset_id: None,
                    source_path: inst.source_path.clone(),
                    source_node: inst.source_node,
                    instance_root,
                },
            );
        }
        node_ids.push(id);
        offsets.insert(id, offset);
        entities.push(entity);
        if let Some(parent) = parent {
            world.set_parent(entity, parent);
        } else {
            root_entity = entity;
        }
        if let UINodeKind::Element(element) = &node.kind {
            pending.extend(element.children.iter().rev().map(|child| (*child, Some(entity))));
        }
    }

    (root_entity, node_ids, offsets)
}

struct SpawnedTree {
    root: Entity,
    authored_nodes: Vec<Entity>,
    authored_children: HashMap<Entity, Vec<Entity>>,
    mounted: HashMap<Uuid, Entity>,
}

/// Spawn every node reachable from `document.root` as ECS element and text
/// entities parented under `canvas`, in document pre-order.
///
/// Nodes expanded from `<acacia-component>` receive `acacia_node::NodeInstance`
/// (on the expansion root) and `acacia_node::NodeInstanceSource` (on every
/// expanded node), matching the engine's node-instance model.
fn spawn_node_document_tree(
    world: &mut World,
    canvas: Entity,
    document: &UINodeDocument,
    base: Option<&str>,
) -> SpawnedTree {
    let mut authored_nodes = Vec::with_capacity(document.nodes.len());
    let mut authored_children: HashMap<Entity, Vec<Entity>> = HashMap::new();
    let mut mounted: HashMap<Uuid, Entity> = HashMap::with_capacity(document.nodes.len());
    let mut pending: Vec<(Uuid, Option<Entity>)> = vec![(document.root, None)];
    let mut root_entity = Entity::PLACEHOLDER;

    while let Some((id, parent)) = pending.pop() {
        let node = document.node(id).expect("validated UI node");
        let entity = match &node.kind {
            UINodeKind::Text(text) => spawn_ui_text(world, UIText::new(canvas, text.as_str(), Some(id))),
            UINodeKind::Element(element) => {
                let mut ui_el = UIElement::new(canvas, element.tag.as_str());
                ui_el.id = element.dom_id.clone();
                ui_el.authored_classes = element.classes.clone();
                ui_el.local_id = element.local_id.clone();
                ui_el.authored_attributes = element.attributes.clone();
                ui_el.authored_inline_style = element.inline_declarations();
                if let Some(base) = base {
                    super::resolve_urls::resolve_declarations(&mut ui_el.authored_inline_style, base);
                    for (name, value) in &mut ui_el.authored_attributes {
                        if super::resolve_urls::is_resource_attribute(&ui_el.tag, name) {
                            *value = super::resolve_urls::resolve(base, value);
                        }
                    }
                }
                ui_el.is_select_picker = element.is_select_picker;
                ui_el.node_id = Some(id);
                spawn_ui_element(world, ui_el)
            }
        };

        mounted.insert(id, entity);
        if let Some(inst) = &node.instance {
            let instance_root = mounted.get(&inst.instance_root).copied().unwrap_or(entity);
            world.insert(
                entity,
                acacia_node::NodeInstanceSource {
                    asset_id: None,
                    source_path: inst.source_path.clone(),
                    source_node: inst.source_node,
                    instance_root,
                },
            );
        }

        authored_nodes.push(entity);
        if let Some(parent) = parent {
            world.set_parent(entity, parent);
            authored_children.entry(parent).or_default().push(entity);
        } else {
            root_entity = entity;
            if world.is_alive(canvas) {
                world.set_parent(entity, canvas);
            }
        }

        if let UINodeKind::Element(element) = &node.kind {
            pending.extend(element.children.iter().rev().map(|child| (*child, Some(entity))));
        }
    }

    SpawnedTree {
        root: root_entity,
        authored_nodes,
        authored_children,
        mounted,
    }
}

/// Where the sheet of stylesheet link `link` sits in
/// `MountedUIInstance::stylesheets`: right after the inline run before it.
const fn linked_stylesheet_position(link: usize) -> usize {
    2 * link + 1
}

fn empty_stylesheet() -> Stylesheet {
    Stylesheet {
        rules: Vec::new().into(),
        keyframes: Vec::new(),
        font_faces: Vec::new(),
        layer_order: Vec::new(),
    }
}

/// The document's inline styles split at each stylesheet link, in tree order.
fn node_document_stylesheets(document: &UINodeDocument, base: Option<&str>) -> Vec<Stylesheet> {
    let sheets = document.parse_inline_stylesheets();
    match base {
        Some(base) => sheets
            .iter()
            .map(|sheet| super::resolve_urls::resolve_stylesheet(sheet, base))
            .collect(),
        None => sheets,
    }
}

impl super::MountedUIInstance {
    /// The document's inline runs, in tree order.
    pub(crate) fn inline_stylesheets(&self) -> impl Iterator<Item = &Stylesheet> {
        self.stylesheets
            .iter()
            .step_by(2)
            .take(self.stylesheet_link_slots.len() + 1)
    }

    /// Put every loaded external sheet into the cascade: a linked one at the
    /// place of each link that names it, and one no link names after the last
    /// inline run.
    pub(crate) fn place_external_stylesheets(&mut self) {
        let links = self.stylesheet_link_slots.len();
        self.stylesheets.truncate(linked_stylesheet_position(links));
        for (link, slot) in self.stylesheet_link_slots.iter().enumerate() {
            self.stylesheets[linked_stylesheet_position(link)] = slot
                .and_then(|slot| self.external_stylesheets.get(slot)?.clone())
                .unwrap_or_else(empty_stylesheet);
        }
        for (slot, sheet) in self.external_stylesheets.iter().enumerate() {
            if let Some(sheet) = sheet
                && !self.stylesheet_link_slots.contains(&Some(slot))
            {
                self.stylesheets.push(sheet.clone());
            }
        }
    }
}
