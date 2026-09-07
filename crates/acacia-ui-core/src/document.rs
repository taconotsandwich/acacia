//! The document a canvas mounts, and the loader that reads one.
//!
//! A document reaches the runtime as the compiled tables an import wrote:
//! bytes carrying their schema version, nodes whose identity is already
//! resolved, and declarations already parsed. Projecting them into the runtime
//! DOM is copying, not parsing — the runtime has no HTML or stylesheet source
//! to interpret.

use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_api::{UiBindingId, UiCollectionFieldId, UiCollectionId};
use acacia_ui_style::keyframes::{KeyframeBlock, KeyframesRule};
use acacia_ui_style::{
    parse_container_condition, parse_media_condition, parse_style_rule, StyleParseError, StyleRule,
    Stylesheet,
};

use crate::compiled::{
    writable_text_slot, CompiledBindingKind, CompiledBindingTarget, CompiledNodeId,
    CompiledNodeKind, CompiledUiDocument,
};
use crate::dom::{DomNode, DomTree};

mod collection;

pub use collection::{UiCollectionField, UiCollectionView, UiItemBinding, UiItemTemplate};

#[derive(Clone)]
pub struct UIDocument {
    pub dom: DomTree,
    pub stylesheets: Vec<Stylesheet>,
    /// External stylesheet paths from `<link rel="stylesheet">` tags, for deferred loading.
    pub css_hrefs: Vec<String>,
    /// The engine packages a runtime must have registered before it may mount
    /// this document. Empty for a document a runtime built itself.
    pub packages: Vec<UiDocumentPackage>,
    /// Every element whose text a mounted instance may replace, in document
    /// order.
    pub text_slots: Vec<UiTextSlot>,
    /// Every named binding slot the document declares, in the order first
    /// bound.
    pub binding_slots: Vec<UiBindingSlot>,
    /// Every element one of those slots drives, in document order.
    pub bindings: Vec<UiBinding>,
    /// Every item template the document declares, in authored order. Each one
    /// is a tree of its own: it is copied into a mounted instance once per
    /// record, and is never part of the mounted document by standing here.
    pub item_templates: Vec<UiItemTemplate>,
    /// Every element that projects a collection, in document order.
    pub collection_views: Vec<UiCollectionView>,
    /// Every record field the templates read, in the order first read.
    pub collection_fields: Vec<UiCollectionField>,
}

/// One element of a mounted document whose text may be replaced.
///
/// The compiler states which elements have a slot; a document the runtime built
/// itself answers the same question with the same rule. An element with mixed
/// content has no slot, so a text write to it is refused instead of deleting
/// what was authored.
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
    pub target: CompiledBindingTarget,
    /// Which of the document's binding slots supplies the value.
    pub slot: u32,
}

impl Resource for UIDocument {}
impl Asset for UIDocument {
    const TYPE_NAME: &'static str = "acacia.uicore.uidocument";
}

/// One engine package a document was compiled against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiDocumentPackage {
    /// The package's owner key.
    pub owner: String,
    /// The authoring schema version the document was compiled against.
    pub schema_version: u32,
    /// The mounted extension the package's elements need, when it names one.
    pub runtime_extension: Option<String>,
}

impl UIDocument {
    /// A document built by the runtime itself, from nodes and rules it owns.
    pub fn new(dom: DomTree, stylesheets: Vec<Stylesheet>) -> Self {
        let text_slots = derived_text_slots(&dom);
        Self {
            dom,
            stylesheets,
            css_hrefs: Vec::new(),
            packages: Vec::new(),
            text_slots,
            // A document the runtime built itself was never authored against a
            // binding name, so nothing declares one.
            binding_slots: Vec::new(),
            bindings: Vec::new(),
            item_templates: Vec::new(),
            collection_views: Vec::new(),
            collection_fields: Vec::new(),
        }
    }

    /// The runtime document `compiled` describes.
    pub fn from_compiled(compiled: &CompiledUiDocument) -> Self {
        let (dom, mounted) = compiled_dom(compiled);
        let mounted_index = |id: CompiledNodeId| mounted.get(id.index() as usize).copied();
        Self {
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
                    })
                })
                .collect(),
            item_templates: collection::item_templates(compiled),
            collection_views: compiled
                .collection_views()
                .iter()
                .filter_map(|view| {
                    Some(UiCollectionView {
                        element: mounted_index(view.element)??,
                        collection: view.collection,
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
            css_hrefs: compiled.stylesheet_links().map(str::to_owned).collect(),
            packages: compiled
                .packages()
                .iter()
                .map(|package| UiDocumentPackage {
                    owner: compiled.string(package.owner).to_owned(),
                    schema_version: package.schema_version,
                    runtime_extension: package
                        .runtime_extension
                        .map(|key| compiled.string(key).to_owned()),
                })
                .collect(),
        }
    }

    /// The writable text slot of `element`, or `None` when its content is not
    /// a slot a consumer may replace.
    pub fn text_slot(&self, element: u32) -> Option<UiTextSlot> {
        self.text_slots
            .iter()
            .find(|slot| slot.element == element)
            .copied()
    }

    /// The binding slot `id` names, and where it stands in the slot table.
    pub fn binding_slot(&self, id: UiBindingId) -> Option<(u32, &UiBindingSlot)> {
        self.binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| (index as u32, &self.binding_slots[index]))
    }

    /// The item template at `index`.
    pub fn item_template(&self, index: u32) -> Option<&UiItemTemplate> {
        self.item_templates.get(index as usize)
    }

    /// The record field `id` names, when a template reads one.
    pub fn collection_field(&self, id: UiCollectionFieldId) -> Option<&UiCollectionField> {
        self.collection_fields.iter().find(|field| field.id == id)
    }

    /// Every element that projects the collection `id`, in document order.
    pub fn collection_views_of(
        &self,
        id: UiCollectionId,
    ) -> impl Iterator<Item = &UiCollectionView> {
        self.collection_views
            .iter()
            .filter(move |view| view.collection == id)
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
        self.bindings
            .iter()
            .filter(move |binding| binding.slot == slot)
    }
}

/// The writable text slots of a document the runtime built itself.
///
/// The compiler answers this for the documents it writes; a projection that
/// builds its own nodes gets the same answer from the same rule rather than a
/// second idea of what a slot is.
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
    mounted: &mut Vec<Option<u32>>,
) -> u32 {
    let index = nodes.len() as u32;
    let Some(node) = compiled.node(id) else {
        return index;
    };
    if let Some(slot) = mounted.get_mut(id.index() as usize) {
        *slot = Some(index);
    }
    let mut dom = match &node.kind {
        CompiledNodeKind::Text(text) => {
            DomNode::new_text(compiled.strings().get(*text).unwrap_or_default())
        }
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
            dom
        }
    };
    dom.parent = parent;
    nodes.push(dom);

    if let CompiledNodeKind::Element(element) = &node.kind {
        for child in &element.children {
            let child = push_compiled_node(compiled, *child, Some(index), nodes, mounted);
            nodes[index as usize].children.push(child);
        }
    }
    index
}

/// The document's authored rules, in the order they were authored in.
fn compiled_stylesheet(compiled: &CompiledUiDocument) -> Stylesheet {
    let mut rules: Vec<_> = compiled.rules().iter().collect();
    rules.sort_by_key(|rule| rule.order);
    let rules: Vec<StyleRule> = rules
        .into_iter()
        .filter_map(|rule| {
            let selector = compiled.string(rule.selector);
            let condition = match rule.condition {
                Some(text) => Some(kept(
                    selector,
                    parse_media_condition(compiled.string(text)),
                )?),
                None => None,
            };
            let containers = rule
                .containers
                .iter()
                .map(|&text| kept(selector, parse_container_condition(compiled.string(text))))
                .collect::<Option<Vec<_>>>()?;
            let declarations = rule.declarations.clone();
            kept(
                selector,
                parse_style_rule(selector, condition, containers, declarations),
            )
        })
        .collect();
    Stylesheet {
        rules,
        keyframes: compiled_keyframes(compiled),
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

/// What reading part of a compiled rule produced, or nothing and a line saying
/// which rule was dropped.
///
/// A rule whose condition cannot be read is dropped rather than applied
/// unconditionally: the author asked for it under that condition, not
/// everywhere. The compiler wrote every one of these in the form this parser
/// produces, so a rejection here means the bytes disagree with the runtime's
/// grammar.
fn kept<T>(selector: &str, read: Result<T, StyleParseError>) -> Option<T> {
    match read {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::warn!(
                target: "acacia_ui::css",
                "dropped compiled rule `{selector}`: {error}"
            );
            None
        }
    }
}

/// Loads the compiled bytes an import wrote into the document a canvas mounts.
pub struct UIDocumentLoader;

impl AssetLoader for UIDocumentLoader {
    type Asset = UIDocument;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<UIDocument, AssetError> {
        let compiled = CompiledUiDocument::from_bytes(bytes).map_err(|error| {
            // Nothing downstream can say why. The canvas that asked for this
            // document simply never mounts, and a canvas that never mounts
            // draws nothing -- the whole failure reaches a player as a blank
            // window. The reason is known here and only here, so this is
            // where it is written. Who was waiting for it is the mounting
            // pass's line to write.
            tracing::error!(
                target: "acacia_ui::document",
                "UI document {} will not load: {error}",
                ctx.asset_id
            );
            AssetError::Deserialize(error.to_string())
        })?;
        Ok(UIDocument::from_compiled(&compiled))
    }

    fn extensions(&self) -> &[&str] {
        &["html"]
    }
}

#[cfg(test)]
#[path = "tests/document/mod.rs"]
mod tests;
