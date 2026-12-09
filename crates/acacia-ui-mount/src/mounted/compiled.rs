use acacia_ui_api::{UiBindingId, UiCollectionFieldId, UiCollectionId, UiPropertyId};
use acacia_ui_core::compiled::{
    CompiledBindingKind, CompiledNodeId, CompiledNodeKind, CompiledUiDocument, writable_text_slot,
};
use acacia_ui_core::dom::{DomNode, DomTree};
use acacia_ui_style::keyframes::{KeyframeBlock, KeyframesRule};
use acacia_ui_style::{FontFaceRule, StyleRule, Stylesheet};
mod collection;
mod table;
pub use collection::{UiCollectionField, UiCollectionView, UiItemBinding, UiItemTemplate};
pub use table::UiTable;

pub(crate) struct MountSeed {
    pub dom: DomTree,
    pub compiled_nodes: Vec<CompiledNodeId>,
    pub stylesheets: Vec<Stylesheet>,
    pub text_slots: Vec<UiTextSlot>,
    pub binding_slots: Vec<UiBindingSlot>,
    pub bindings: Vec<UiBinding>,
    pub item_templates: Vec<UiItemTemplate>,
    pub collection_views: Vec<UiCollectionView>,
    pub tables: Vec<UiTable>,
    /// Every record field the templates read, in the order first read.
    pub collection_fields: Vec<UiCollectionField>,
}

/// One element of a mounted document whose text may be replaced.
///
/// Compiled text slots are remapped onto the mounted node array. Mixed content
/// has no writable slot, so text writes preserve authored children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiTextSlot {
    /// The element that owns the slot.
    pub element: u32,
    /// The authored text node the slot writes, or `None` when the element was
    /// authored empty.
    pub text: Option<u32>,
}

/// One named binding slot a mounted document declares.
///
/// The name is the slot: the identity is derived from it, so a consumer reaches
/// a slot by the name the document was authored with rather than by asking a
/// running engine what number it was given. The kind was decided at compile
/// time, so applying a value is a check against one number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiBindingSlot {
    /// The identity derived from the slot's name.
    pub id: UiBindingId,
    /// The authored binding name.
    pub name: String,
    /// The kind of value the slot carries.
    pub kind: CompiledBindingKind,
}

/// One mounted element a binding slot drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiBinding {
    /// The mounted element carrying the binding.
    pub element: u32,
    /// The typed target the binding drives on it.
    pub target: UiPropertyId,
    /// Which of the document's binding slots supplies the value.
    pub slot: u32,
    /// Whether to negate the Boolean slot value before driving `target`.
    pub inverted: bool,
}

impl MountSeed {
    /// Derive the initial mounted fields from validated compiled tables.
    pub(crate) fn from_compiled(compiled: &CompiledUiDocument) -> Self {
        let (dom, mounted) = compiled_dom(compiled);
        let mounted_index = |id: CompiledNodeId| mounted.get(id.index() as usize).copied();
        Self {
            compiled_nodes: compiled_identities(&mounted, dom.nodes.len()),
            text_slots: compiled
                .text_slots()
                .iter()
                .filter_map(|slot| {
                    Some(UiTextSlot {
                        element: mounted_index(slot.element)??,
                        text: match slot.text {
                            Some(text) => Some(mounted_index(text)??),
                            None => None,
                        },
                    })
                })
                .collect(),
            binding_slots: compiled
                .binding_slots()
                .iter()
                .map(|slot| UiBindingSlot {
                    id: slot.id,
                    name: compiled.string(slot.name).to_owned(),
                    kind: slot.kind,
                })
                .collect(),
            bindings: compiled
                .bindings()
                .iter()
                .filter_map(|binding| {
                    Some(UiBinding {
                        element: mounted_index(binding.element)??,
                        target: binding.target,
                        slot: binding.slot,
                        inverted: binding.inverted,
                    })
                })
                .collect(),
            item_templates: collection::item_templates(compiled),
            tables: table::tables(compiled, &mounted),
            collection_views: compiled
                .collection_views()
                .iter()
                .filter_map(|view| {
                    Some(UiCollectionView {
                        element: mounted_index(view.element)??,
                        collection: view.collection,
                        overscan: view.overscan,
                        name: compiled.string(view.name).to_owned(),
                        template: view.template,
                    })
                })
                .collect(),
            collection_fields: compiled
                .collection_fields()
                .iter()
                .map(|field| UiCollectionField {
                    id: field.id,
                    name: compiled.string(field.name).to_owned(),
                    kind: field.kind,
                })
                .collect(),
            dom,
            stylesheets: vec![compiled_stylesheet(compiled)],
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

impl super::MountedUiInstance {
    /// The writable text slot of `element`, or `None` when its content is not
    /// a slot a consumer may replace.
    pub fn text_slot(&self, element: u32) -> Option<UiTextSlot> {
        self.text_slots.iter().find(|slot| slot.element == element).copied()
    }

    /// The binding slot `id` names, and where it stands in the slot table.
    pub fn binding_slot(&self, id: UiBindingId) -> Option<(u32, &UiBindingSlot)> {
        self.binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| (index as u32, &self.binding_slots[index]))
    }

    /// The item template at `index`.
    pub(crate) fn item_template(&self, index: u32) -> Option<&UiItemTemplate> {
        self.item_templates.get(index as usize)
    }

    /// The record field `id` names, when a template reads one.
    pub(crate) fn collection_field(&self, id: UiCollectionFieldId) -> Option<&UiCollectionField> {
        self.collection_fields.iter().find(|field| field.id == id)
    }

    /// Every element that projects the collection `id`, in document order.
    pub(crate) fn collection_views_of(&self, id: UiCollectionId) -> impl Iterator<Item = &UiCollectionView> {
        self.collection_views.iter().filter(move |view| view.collection == id)
    }

    /// Whether this document projects the collection `id` anywhere.
    pub fn declares_collection(&self, id: UiCollectionId) -> bool {
        self.collection_views_of(id).next().is_some()
    }

    /// Every element the slot at `slot` drives, in document order.
    ///
    /// A name bound by several elements is one slot: one write drives every
    /// element that carries it.
    pub fn bindings_of(&self, slot: u32) -> impl Iterator<Item = &UiBinding> {
        self.bound_elements.iter().filter(move |binding| binding.slot == slot)
    }
}

/// Remap template text slots using the compiler's writable-content rule.
pub(crate) fn derived_text_slots(dom: &DomTree) -> Vec<UiTextSlot> {
    (0..dom.nodes.len() as u32)
        .filter(|index| dom.nodes[*index as usize].is_element())
        .filter_map(|element| {
            let children = dom.nodes[element as usize]
                .children
                .iter()
                .map(|child| (*child, dom.nodes[*child as usize].is_text()));
            writable_text_slot(children).map(|text| UiTextSlot { element, text })
        })
        .collect()
}

/// The compiled node table as runtime DOM nodes, in document order from the
/// compiled root, and where each compiled node landed.
fn compiled_dom(compiled: &CompiledUiDocument) -> (DomTree, Vec<Option<u32>>) {
    let mut nodes = Vec::with_capacity(compiled.nodes().len());
    let mut mounted = vec![None; compiled.nodes().len()];
    push_compiled_node(compiled, compiled.root(), None, &mut nodes, &mut mounted);
    (DomTree { nodes, root: 0 }, mounted)
}

pub(crate) fn push_compiled_node(
    compiled: &CompiledUiDocument,
    id: CompiledNodeId,
    parent: Option<u32>,
    nodes: &mut Vec<DomNode>,
    mounted: &mut [Option<u32>],
) -> u32 {
    let root = nodes.len() as u32;
    let mut pending = vec![(id, parent)];
    while let Some((id, parent)) = pending.pop() {
        let index = nodes.len() as u32;
        let node = compiled.node(id).expect("validated compiled node");
        mounted[id.index() as usize] = Some(index);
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
                // A compiled declaration is the specified declaration the style
                // parser produced, so the runtime takes it as it is.
                dom.inline_style = element.inline_style.clone();
                dom.on_events = element.on_events;
                dom.stop_events = element.stop_events;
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

/// The document's authored rules, in the order they were authored in.
fn compiled_stylesheet(compiled: &CompiledUiDocument) -> Stylesheet {
    let mut rules: Vec<_> = compiled.rules().iter().collect();
    rules.sort_by_key(|rule| rule.order);
    let rules: Vec<StyleRule> = rules
        .into_iter()
        .map(|rule| StyleRule {
            selectors: vec![rule.selector.clone()],
            condition: rule.condition.clone(),
            containers: rule.containers.clone(),
            declarations: rule.declarations.clone(),
        })
        .collect();
    Stylesheet {
        rules: rules.into(),
        keyframes: compiled_keyframes(compiled),
        font_faces: compiled_font_faces(compiled),
    }
}

/// The document's `@keyframes` rules, in the order they were authored in.
///
/// Nothing here is re-read: a compiled keyframe already holds the declarations
/// the style parser produced, so projecting one is interning its name back into
/// a string and copying what it says.
fn compiled_keyframes(compiled: &CompiledUiDocument) -> Vec<KeyframesRule> {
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

fn compiled_font_faces(compiled: &CompiledUiDocument) -> Vec<FontFaceRule> {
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
