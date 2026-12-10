//! Compiling authored elements: identity, attributes, slots, and bindings.

use acacia_ui_api::{UiAuthoringEntry, UiAuthoringEntryKind, UiAuthoringObligation};
use acacia_ui_core::authoring::{
    EVENT_LISTEN_ATTRIBUTE, EVENT_STOP_ATTRIBUTE, authored_event, is_author_data_attribute,
};

#[path = "select.rs"]
mod select;
#[path = "table.rs"]
mod table;
use acacia_ui_api::audio_cue::AudioCueSource;
use acacia_ui_core::compiled::{
    CompiledAttribute, CompiledElement, CompiledLocalId, CompiledNode, CompiledNodeId, CompiledNodeKind,
    CompiledPackageElement, CompiledPackageRequirement, CompiledStringId, CompiledTextSlot, bound_property,
    writable_text_slot,
};
use acacia_ui_core::dom::is_inline_text_element;
use acacia_ui_style::{AudioCue, AudioCueSlot};

use crate::compile::DocumentBuilder;
use crate::compile::component::{COMPONENT_LINK_REL, COMPONENT_TAG, ComponentDefinitions, SLOT_ATTRIBUTE, SLOT_TAG};
use crate::compile::template::{ITEM_KEY_ATTRIBUTE, ITEM_TEMPLATE_ATTRIBUTE, ITEMS_ATTRIBUTE, TEMPLATE_TAG};
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{LOCAL_ID_ATTRIBUTE, UiSourceDocument, UiSourceElement, UiSourceNodeKind, UiSourceRange};

impl DocumentBuilder<'_> {
    /// Compile the node at `index` and everything under it.
    pub(crate) fn compile_node(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        parent: Option<CompiledNodeId>,
    ) -> Option<CompiledNodeId> {
        let node = source.node(index)?;
        let range = node.range();
        match &node.kind {
            UiSourceNodeKind::Text(text) => Some(self.push_text(text, range, parent)),
            UiSourceNodeKind::Element(element) => Some(self.push_element(source, index, element, range, parent)),
        }
    }

    fn push(&mut self, node: CompiledNode, range: UiSourceRange) -> CompiledNodeId {
        let id = CompiledNodeId::new(self.nodes.len() as u32);
        self.nodes.push(node);
        self.source_ranges.push(range);
        id
    }

    /// Compile one child, which may be a definition that compiles to nothing
    /// or an instance that compiles to a whole body.
    pub(crate) fn compile_child(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        parent: Option<CompiledNodeId>,
        siblings: &[u32],
        out: &mut Vec<CompiledNodeId>,
    ) {
        let Some(node) = source.node(index) else {
            return;
        };
        if let Some(element) = node.element() {
            if element.tag == "link"
                && element
                    .attribute("rel")
                    .is_some_and(|rel| rel.eq_ignore_ascii_case(COMPONENT_LINK_REL))
            {
                return;
            }
            match element.tag.as_str() {
                "head" | COMPONENT_TAG | TEMPLATE_TAG => return,
                SLOT_TAG => {
                    return self.expand_slot(source, index, element, parent, out);
                }
                tag if self.components.contains(tag) => {
                    return self.expand_use(source, index, element, node.range(), parent, out);
                }
                _ => {}
            }
        }
        if node.text().is_some_and(|text| text.trim().is_empty())
            && holds_elements(source, siblings)
            && !(separates_elements(source, index, siblings)
                && may_share_a_line(source, index, siblings, &self.components))
        {
            return;
        }
        if let Some(child) = self.compile_node(source, index, parent) {
            out.push(child);
        }
    }

    fn push_text(&mut self, text: &str, range: UiSourceRange, parent: Option<CompiledNodeId>) -> CompiledNodeId {
        let text = self.intern_substituted(text, range);
        let instance = self.expansion.instance;
        self.push(
            CompiledNode {
                parent,
                instance,
                kind: CompiledNodeKind::Text(text),
            },
            range,
        )
    }

    fn push_element(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        element: &UiSourceElement,
        range: UiSourceRange,
        parent: Option<CompiledNodeId>,
    ) -> CompiledNodeId {
        let entry = self.declared_element(&element.tag, range);
        let tag = self.strings.intern(&element.tag);
        let instance = self.expansion.instance;
        let id = self.push(
            CompiledNode {
                parent,
                instance,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag,
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style: Vec::new(),
                    on_events: 0,
                    stop_events: 0,
                    is_select_picker: false,
                    children: Vec::new(),
                }),
            },
            range,
        );
        if let Some(entry) = entry {
            self.record_package_element(&entry, id);
        }

        let is_virtual_table = element.tag == "table"
            && (element.attribute(ITEMS_ATTRIBUTE).is_some() || element.attribute(ITEM_TEMPLATE_ATTRIBUTE).is_some());
        let mut compiled = self.compile_attributes(element, index, id, range);
        let select_children =
            (element.tag == "select").then(|| self.compile_select(source, index, id, range, &mut compiled));
        let picker = select_children.as_ref().and_then(|children| children.first().copied());
        let children = select_children.unwrap_or_else(|| self.compile_children(source, index, id));
        let slot = text_slot(&children, &self.nodes);
        if let CompiledNodeKind::Element(node) = &mut self.nodes[id.index() as usize].kind {
            node.dom_id = compiled.dom_id;
            node.classes = compiled.classes;
            node.local_id = compiled.local_id;
            node.attributes = compiled.attributes;
            node.inline_style = compiled.inline_style;
            node.on_events = compiled.on_events;
            node.stop_events = compiled.stop_events;
            node.children = children;
        }
        if let Some(text) = slot {
            self.text_slots.push(CompiledTextSlot { element: id, text });
        }
        self.validate_panel(id, range);
        self.record_bindings(element, id, slot.is_some(), range);
        self.record_collection_view(element, picker.unwrap_or(id), range);
        if is_virtual_table {
            self.record_table(id, range);
        }
        id
    }

    /// The manifest entry that declares `<tag>`, or an error naming it.
    fn declared_element(&mut self, tag: &str, range: UiSourceRange) -> Option<UiAuthoringEntry> {
        let entry = self.manifest.entry(UiAuthoringEntryKind::Element, tag).cloned();
        if entry.is_none() {
            self.error(range, UiCompileErrorKind::UnknownElement { tag: tag.to_owned() });
        }
        entry
    }

    /// Record what an element owned by a package needs from the runtime.
    fn record_package_element(&mut self, entry: &UiAuthoringEntry, element: CompiledNodeId) {
        let UiAuthoringObligation::Package { owner, .. } = entry.obligation() else {
            return;
        };
        let Some(package) = self.manifest.package(owner) else {
            return;
        };
        let owner_id = self.strings.intern(owner.as_str());
        let index = match self.packages.iter().position(|known| known.owner == owner_id) {
            Some(index) => index,
            None => {
                let runtime_extension = package.runtime_extension().map(|key| self.strings.intern(key.as_str()));
                self.packages.push(CompiledPackageRequirement {
                    owner: owner_id,
                    schema_version: package.schema_version(),
                    runtime_extension,
                });
                self.packages.len() - 1
            }
        };
        self.package_elements.push(CompiledPackageElement {
            element,
            entry: entry.id(),
            package: index as u32,
        });
    }

    fn compile_attributes(
        &mut self,
        element: &UiSourceElement,
        index: u32,
        id: CompiledNodeId,
        range: UiSourceRange,
    ) -> CompiledAttributes {
        let mut compiled = CompiledAttributes::default();
        for (name, value) in &element.attributes {
            let value = &self.substitute(value, range);
            match name.as_str() {
                "id" => compiled.dom_id = Some(self.strings.intern(value)),
                "class" => {
                    compiled.classes = value
                        .split_whitespace()
                        .map(|class| self.strings.intern(class))
                        .collect()
                }
                "style" => compiled.inline_style = self.compile_inline_style(value, range),
                "material" => {
                    let rebased = if value.is_empty() || value.starts_with('$') || value.eq_ignore_ascii_case("none") {
                        value.to_owned()
                    } else {
                        self.resource_href(value, range)
                    };
                    let name = self.strings.intern(name);
                    let value = self.strings.intern(&rebased);
                    compiled.attributes.push(CompiledAttribute { name, value });
                }
                name if AudioCueSlot::is_cue_source_name(name) => {
                    let rebased = self.rebase_audio_cue_attribute(value, range);
                    let name = self.strings.intern(name);
                    let value = self.strings.intern(&rebased);
                    compiled.attributes.push(CompiledAttribute { name, value });
                }
                LOCAL_ID_ATTRIBUTE => compiled.local_id = self.compile_local_id(value, index, id, range),
                ITEM_TEMPLATE_ATTRIBUTE | SLOT_ATTRIBUTE => {}
                ITEM_KEY_ATTRIBUTE => {
                    // A key names one record, so it belongs on the element a
                    // record is projected as and nowhere else. The template's
                    // own root is checked for it; anywhere else the attribute
                    // would say nothing, so it is refused rather than dropped.
                    let root = self.nodes[id.index() as usize].parent.is_none();
                    if self.template.is_none() || !root {
                        self.error(range, UiCompileErrorKind::ItemKeyOutsideTemplate);
                    }
                }
                EVENT_LISTEN_ATTRIBUTE => compiled.on_events = self.compile_events(name, value, range),
                EVENT_STOP_ATTRIBUTE => compiled.stop_events = self.compile_events(name, value, range),
                _ if bound_property(name).is_some() => {}
                _ if self.manifest.entry(UiAuthoringEntryKind::Attribute, name).is_none()
                    && !is_author_data_attribute(name) =>
                {
                    self.error(range, UiCompileErrorKind::UnknownAttribute { name: name.to_owned() });
                }
                _ => {
                    let name = self.strings.intern(name);
                    let value = self.strings.intern(value);
                    compiled.attributes.push(CompiledAttribute { name, value });
                }
            }
        }
        compiled
    }

    /// The set of events `value` names on `attribute`, one bit per event.
    ///
    /// The value is a space-separated list of event names. A name no published
    /// event spells is refused rather than dropped, because an ancestor that
    /// asked for it would wait for a record that never comes; so is an empty
    /// list, which says nothing.
    fn compile_events(&mut self, attribute: &str, value: &str, range: UiSourceRange) -> u32 {
        let mut events = 0;
        for name in value.split_whitespace() {
            match authored_event(name) {
                Some(event) => events |= event.bit(),
                None => self.error(
                    range,
                    UiCompileErrorKind::UnknownEvent {
                        attribute: attribute.to_owned(),
                        value: name.to_owned(),
                    },
                ),
            }
        }
        if value.trim().is_empty() {
            self.error(
                range,
                UiCompileErrorKind::EmptyEventList {
                    attribute: attribute.to_owned(),
                },
            );
        }
        events
    }

    /// Check and record one authored `acacia-id`.
    ///
    /// An identity is recorded once per expansion, so the element it names is
    /// addressed inside the instance it stands in. The same authored element
    /// declaring it again in the next expansion is that same identity; a
    /// second authored element claiming the name is a duplicate wherever it
    /// stands, because a definition and the document that uses it are one
    /// source file and the editor addresses an identity by the element that
    /// carries it.
    fn compile_local_id(
        &mut self,
        value: &str,
        index: u32,
        element: CompiledNodeId,
        range: UiSourceRange,
    ) -> Option<CompiledStringId> {
        if value.is_empty() {
            self.error(range, UiCompileErrorKind::EmptyLocalId);
            return None;
        }
        if !is_authoring_identity(value) {
            self.error(
                range,
                UiCompileErrorKind::InvalidLocalId {
                    value: value.to_owned(),
                },
            );
            return None;
        }
        let name = self.strings.intern(value);
        let declared = self
            .declared_ids
            .iter()
            .find(|(known, template, _)| *known == name && *template == self.template)
            .map(|(_, _, declarer)| *declarer);
        match declared {
            Some(declarer) if declarer != index => {
                self.error(
                    range,
                    UiCompileErrorKind::DuplicateLocalId {
                        value: value.to_owned(),
                    },
                );
                return None;
            }
            Some(_) => {}
            None => self.declared_ids.push((name, self.template, index)),
        }
        self.local_ids.push(CompiledLocalId { name, element });
        Some(name)
    }

    /// Compile every child, dropping boundary indentation while retaining
    /// whitespace that may separate inline siblings after styles resolve.
    fn compile_children(&mut self, source: &UiSourceDocument, index: u32, id: CompiledNodeId) -> Vec<CompiledNodeId> {
        let Some(node) = source.node(index) else {
            return Vec::new();
        };
        let children = node.children.clone();
        let mut compiled = Vec::with_capacity(children.len());
        for child in &children {
            self.compile_child(source, *child, Some(id), &children, &mut compiled);
        }
        compiled
    }
}

/// Whether a child mounts or expands into content. Definitions do not
/// contribute a box or text that neighboring whitespace could separate.
fn holds_elements(source: &UiSourceDocument, children: &[u32]) -> bool {
    children.iter().any(|child| {
        source
            .node(*child)
            .and_then(|child| child.element())
            .is_some_and(|element| !matches!(element.tag.as_str(), COMPONENT_TAG | TEMPLATE_TAG))
    })
}

fn separates_elements(source: &UiSourceDocument, index: u32, siblings: &[u32]) -> bool {
    let Some(position) = siblings.iter().position(|child| *child == index) else {
        return false;
    };
    holds_elements(source, &siblings[..position]) && holds_elements(source, &siblings[position + 1..])
}

/// Whether whitespace among `siblings` can land inside a paragraph, which takes
/// text or nothing but inline elements. Any other sibling leaves them boxes that
/// the whitespace does not separate. What an expansion holds mounts beside
/// whatever its use site holds, so only its own use can tell.
fn may_share_a_line(
    source: &UiSourceDocument,
    index: u32,
    siblings: &[u32],
    components: &ComponentDefinitions,
) -> bool {
    let parent = source
        .node(index)
        .and_then(|node| node.parent)
        .and_then(|parent| source.node(parent))
        .and_then(|parent| parent.element());
    let nodes = || siblings.iter().filter_map(|sibling| source.node(*sibling));
    parent.is_none_or(|parent| is_inline_text_element(&parent.tag) || expands(&parent.tag, components))
        || nodes().any(|node| node.text().is_some_and(|text| !text.trim().is_empty()))
        || nodes()
            .filter_map(|node| node.element())
            .all(|element| is_inline_text_element(&element.tag) || expands(&element.tag, components))
}

fn expands(tag: &str, components: &ComponentDefinitions) -> bool {
    matches!(tag, COMPONENT_TAG | SLOT_TAG | TEMPLATE_TAG) || components.contains(tag)
}

/// The parts of an element that are normalized out of its attribute list.
#[derive(Default)]
struct CompiledAttributes {
    dom_id: Option<CompiledStringId>,
    classes: Vec<CompiledStringId>,
    local_id: Option<CompiledStringId>,
    attributes: Vec<CompiledAttribute>,
    inline_style: Vec<acacia_ui_core::compiled::CompiledDeclaration>,
    on_events: u32,
    stop_events: u32,
}

/// The writable text slot `children` form, or `None` when replacing the
/// element's text would delete authored content.
fn text_slot(children: &[CompiledNodeId], nodes: &[CompiledNode]) -> Option<Option<CompiledNodeId>> {
    writable_text_slot(children.iter().map(|child| {
        (
            *child,
            matches!(nodes[child.index() as usize].kind, CompiledNodeKind::Text(_)),
        )
    }))
}

/// Whether `value` is an authoring identity.
///
/// One statement of the `acacia-id` grammar: a letter, then letters,
/// digits, `-` or `_`. The editor stamps ids against this rather than keeping
/// a second idea of what an identity is.
pub fn is_authoring_identity(value: &str) -> bool {
    let mut characters = value.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|rest| rest.is_ascii_alphanumeric() || matches!(rest, '-' | '_'))
}

impl DocumentBuilder<'_> {
    fn rebase_audio_cue_attribute(&self, value: &str, range: UiSourceRange) -> String {
        let Some(cue) = AudioCue::parse_attribute(value) else {
            return value.to_owned();
        };
        let AudioCueSource::Url(url) = &cue.source else {
            return value.to_owned();
        };
        if url.starts_with('$') {
            return value.to_owned();
        }
        let rebased = self.resource_href(url, range);
        if rebased == *url {
            return value.to_owned();
        }
        let formatted_source = if rebased.contains(char::is_whitespace) {
            format!("url(\"{}\")", rebased.replace('"', "\\\""))
        } else {
            rebased
        };
        if (cue.volume - 1.0).abs() <= f32::EPSILON {
            formatted_source
        } else {
            format!("{formatted_source} {}", cue.volume)
        }
    }
}
