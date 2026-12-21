use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId};
use acacia_ui_core::compiled::{
    CompiledBindingKind, CompiledBindingTarget, CompiledNodeId, CompiledNodeKind, CompiledUIDocument,
    writable_text_slot,
};
use acacia_ui_core::dom::{DomNode, DomTree};
use acacia_ui_style::keyframes::{KeyframeBlock, KeyframesRule};
use acacia_ui_style::{FontFaceRule, StyleRule, Stylesheet};

mod collection;
mod table;
pub use collection::{UICollectionField, UICollectionView, UIItemBinding, UIItemTemplate, UITemplateTextSlot};
pub use table::{UITable, UITableColumn};

use crate::components::{UIElement, UIText, register_ui_element_components, spawn_ui_element, spawn_ui_text};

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
/// Compiled text slots are remapped onto the spawned ECS element/text entities.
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
    pub kind: CompiledBindingKind,
}

/// One mounted element entity a binding slot drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIBinding {
    /// The mounted element entity carrying the binding.
    pub element: Entity,
    /// The typed property or inline custom property target the binding drives.
    pub target: CompiledBindingTarget,
    /// Which of the document's binding slots supplies the value.
    pub slot: u32,
    /// Whether to negate the Boolean slot value before driving `target`.
    pub inverted: bool,
}

impl MountSeed {
    /// Spawn the authored ECS element and text entities under `canvas` and
    /// derive the initial mounted tables from `compiled`.
    pub(crate) fn spawn_from_compiled(
        world: &mut World,
        canvas: Entity,
        compiled: &CompiledUIDocument,
        document_key: Option<&str>,
    ) -> Self {
        register_ui_element_components(world);
        let base = super::resolve_urls::base_of(document_key);
        let SpawnedCompiledTree {
            root,
            authored_nodes,
            authored_children,
            mounted,
        } = spawn_compiled_tree(world, canvas, compiled, base);
        let mounted_entity = |id: CompiledNodeId| mounted.get(id.value() as usize).copied().flatten();
        let collection_views: Vec<UICollectionView> = compiled
            .collection_views()
            .iter()
            .filter_map(|view| {
                Some(UICollectionView {
                    element: mounted_entity(view.element)?,
                    collection: view.collection,
                    overscan: view.overscan,
                    name: compiled.string(view.name).to_owned(),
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
        Self {
            root,
            authored_nodes,
            authored_children: view_children,
            text_slots: compiled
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
            binding_slots: compiled
                .binding_slots()
                .iter()
                .map(|slot| UIBindingSlot {
                    id: slot.id,
                    name: compiled.string(slot.name).to_owned(),
                    kind: slot.kind,
                })
                .collect(),
            bindings: compiled
                .bindings()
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
            item_templates: collection::item_templates(compiled, base),
            tables: table::tables(compiled, &mounted),
            collection_views,
            collection_fields: compiled
                .collection_fields()
                .iter()
                .map(|field| UICollectionField {
                    id: field.id,
                    name: compiled.string(field.name).to_owned(),
                    kind: field.kind,
                })
                .collect(),
            stylesheets: compiled_stylesheets(compiled, base),
        }
    }
}

pub(super) fn compiled_identities(mounted: &[Option<u32>], count: usize) -> Vec<CompiledNodeId> {
    let mut identities = vec![CompiledNodeId::new(0); count];
    for (compiled, node) in mounted.iter().enumerate() {
        if let Some(node) = node {
            identities[*node as usize] = CompiledNodeId::new(compiled as u32);
        }
    }
    identities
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

/// Remap template text slots using the compiler's writable-content rule.
pub(crate) fn derived_text_slots(dom: &DomTree) -> Vec<UITemplateTextSlot> {
    (0..dom.nodes.len() as u32)
        .filter(|index| dom.nodes[*index as usize].is_element())
        .filter_map(|element| {
            let children = dom.nodes[element as usize]
                .children
                .iter()
                .map(|child| (*child, dom.nodes[*child as usize].is_text()));
            writable_text_slot(children).map(|text| UITemplateTextSlot { element, text })
        })
        .collect()
}

struct SpawnedCompiledTree {
    root: Entity,
    authored_nodes: Vec<Entity>,
    authored_children: HashMap<Entity, Vec<Entity>>,
    mounted: Vec<Option<Entity>>,
}

/// Spawn every node reachable from `compiled.root()` as ECS element and text
/// entities parented under `canvas`, in document pre-order.
fn spawn_compiled_tree(
    world: &mut World,
    canvas: Entity,
    compiled: &CompiledUIDocument,
    base: Option<&str>,
) -> SpawnedCompiledTree {
    let mut authored_nodes = Vec::with_capacity(compiled.nodes().len());
    let mut authored_children: HashMap<Entity, Vec<Entity>> = HashMap::new();
    let mut mounted = vec![None; compiled.nodes().len()];
    let mut pending: Vec<(CompiledNodeId, Option<Entity>)> = vec![(compiled.root(), None)];
    let mut root_entity = Entity::PLACEHOLDER;

    while let Some((id, parent)) = pending.pop() {
        let node = compiled.node(id).expect("validated compiled node");
        let entity = match &node.kind {
            CompiledNodeKind::Text(text) => {
                let authored = compiled.strings().get(*text).unwrap_or_default();
                spawn_ui_text(world, UIText::new(canvas, authored, Some(id)))
            }
            CompiledNodeKind::Element(element) => {
                let mut ui_el = UIElement::new(canvas, compiled.string(element.tag));
                ui_el.id = element.dom_id.map(|dom_id| compiled.string(dom_id).to_owned());
                ui_el.authored_classes = element
                    .classes
                    .iter()
                    .map(|class| compiled.string(*class).to_owned())
                    .collect();
                ui_el.local_id = element.local_id.map(|lid| compiled.string(lid).to_owned());
                ui_el.authored_attributes = element
                    .attributes
                    .iter()
                    .map(|attribute| {
                        (
                            compiled.string(attribute.name).to_owned(),
                            compiled.string(attribute.value).to_owned(),
                        )
                    })
                    .collect();
                ui_el.authored_inline_style = element.inline_style.clone();
                if let Some(base) = base {
                    super::resolve_urls::resolve_declarations(&mut ui_el.authored_inline_style, base);
                    for (name, value) in &mut ui_el.authored_attributes {
                        if super::resolve_urls::is_resource_attribute(&ui_el.tag, name) {
                            *value = super::resolve_urls::resolve(base, value);
                        }
                    }
                }
                ui_el.is_select_picker = element.is_select_picker;
                ui_el.compiled_node = Some(id);
                spawn_ui_element(world, ui_el)
            }
        };

        mounted[id.value() as usize] = Some(entity);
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

        if let CompiledNodeKind::Element(element) = &node.kind {
            pending.extend(element.children.iter().rev().map(|child| (*child, Some(entity))));
        }
    }

    SpawnedCompiledTree {
        root: root_entity,
        authored_nodes,
        authored_children,
        mounted,
    }
}

/// Build an authored template prototype [`DomTree`] from `compiled`.
pub(crate) fn push_compiled_node(
    compiled: &CompiledUIDocument,
    id: CompiledNodeId,
    parent: Option<u32>,
    nodes: &mut Vec<DomNode>,
    mounted: &mut [Option<u32>],
    base: Option<&str>,
) -> u32 {
    let root = nodes.len() as u32;
    let mut pending = vec![(id, parent)];
    while let Some((id, parent)) = pending.pop() {
        let index = nodes.len() as u32;
        let node = compiled.node(id).expect("validated compiled node");
        mounted[id.value() as usize] = Some(index);
        let mut dom = match &node.kind {
            CompiledNodeKind::Text(text) => DomNode::new_text(compiled.strings().get(*text).unwrap_or_default()),
            CompiledNodeKind::Element(element) => {
                let mut dom = DomNode::new(compiled.string(element.tag));
                dom.id = element.dom_id.map(|id| compiled.string(id).to_owned());
                dom.classes = element
                    .classes
                    .iter()
                    .map(|class| compiled.string(*class).to_owned())
                    .collect();
                dom.local_id = element.local_id.map(|id| compiled.string(id).to_owned());
                dom.attributes = element
                    .attributes
                    .iter()
                    .map(|attribute| {
                        (
                            compiled.string(attribute.name).to_owned(),
                            compiled.string(attribute.value).to_owned(),
                        )
                    })
                    .collect();
                dom.inline_style = element.inline_style.clone();
                if let Some(base) = base {
                    super::resolve_urls::resolve_declarations(&mut dom.inline_style, base);
                    for (name, value) in &mut dom.attributes {
                        if super::resolve_urls::is_resource_attribute(&dom.tag, name) {
                            *value = super::resolve_urls::resolve(base, value);
                        }
                    }
                }
                dom.is_select_picker = element.is_select_picker;
                dom
            }
        };
        dom.parent = parent;
        nodes.push(dom);
        if let Some(parent) = parent {
            nodes[parent as usize].children.push(index);
        }
        if let CompiledNodeKind::Element(element) = &node.kind {
            pending.extend(element.children.iter().rev().map(|child| (*child, Some(index))));
        }
    }
    root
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
fn compiled_stylesheets(compiled: &CompiledUIDocument, base: Option<&str>) -> Vec<Stylesheet> {
    let links = compiled.stylesheet_links();
    let mut rules = compiled_rules(compiled).into_iter();
    let mut keyframes = compiled_keyframes(compiled).into_iter();
    let mut font_faces = compiled_font_faces(compiled).into_iter();
    let mut layer_order = compiled.layer_order().iter().cloned();
    let mut taken = (0, 0, 0, 0);
    let mut sheets = Vec::with_capacity(linked_stylesheet_position(links.len()));
    for link in links {
        let place = (
            link.rules as usize,
            link.keyframes as usize,
            link.font_faces as usize,
            link.layers as usize,
        );
        sheets.push(Stylesheet {
            rules: rules.by_ref().take(place.0 - taken.0).collect::<Vec<_>>().into(),
            keyframes: keyframes.by_ref().take(place.1 - taken.1).collect(),
            font_faces: font_faces.by_ref().take(place.2 - taken.2).collect(),
            layer_order: layer_order.by_ref().take(place.3 - taken.3).collect(),
        });
        sheets.push(empty_stylesheet());
        taken = place;
    }
    sheets.push(Stylesheet {
        rules: rules.collect::<Vec<_>>().into(),
        keyframes: keyframes.collect(),
        font_faces: font_faces.collect(),
        layer_order: layer_order.collect(),
    });
    match base {
        Some(base) => sheets
            .iter()
            .map(|sheet| super::resolve_urls::resolve_stylesheet(sheet, base))
            .collect(),
        None => sheets,
    }
}

fn compiled_rules(compiled: &CompiledUIDocument) -> Vec<StyleRule> {
    let mut rules: Vec<_> = compiled.rules().iter().collect();
    rules.sort_by_key(|rule| rule.order);
    rules
        .into_iter()
        .map(|rule| StyleRule {
            selectors: vec![rule.selector.clone()],
            condition: rule.condition.clone(),
            containers: rule.containers.clone(),
            layer: rule.layer.clone(),
            declarations: rule.declarations.clone(),
        })
        .collect()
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

fn compiled_keyframes(compiled: &CompiledUIDocument) -> Vec<KeyframesRule> {
    compiled
        .keyframes()
        .iter()
        .map(|rule| KeyframesRule {
            name: compiled.string(rule.name).to_owned(),
            blocks: rule
                .blocks
                .iter()
                .map(|block| KeyframeBlock {
                    offsets: block.offsets.clone(),
                    declarations: block.declarations.clone(),
                })
                .collect(),
        })
        .collect()
}

fn compiled_font_faces(compiled: &CompiledUIDocument) -> Vec<FontFaceRule> {
    compiled
        .font_faces()
        .iter()
        .map(|face| FontFaceRule {
            family: compiled.string(face.family).to_owned(),
            src: compiled.string(face.src).to_owned(),
            weight: face.weight,
            style: face.style,
        })
        .collect()
}
