//! Item templates: what a record looks like, compiled once.
//!
//! A `<template>` is read here and never reaches the document as a child of
//! anything. Its body is compiled once, as a subgraph the document's root does
//! not walk to, and an element that writes `acacia-items` names it rather than
//! holding it. That is the whole difference between a template and a component:
//! a component is expanded at compile time into the place it was used, and a
//! template is copied at run time, once per record.

use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};
use acacia_ui_core::compiled::{
    CompiledCollectionView, CompiledItemTemplate, CompiledNodeId, CompiledNodeKind, KEY_REFERENCE,
};

use crate::compile::component::{NAME_ATTRIBUTE, identity};
use crate::compile::{DocumentBuilder, is_authoring_identity};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceElement, UISourceRange};

/// The tag that declares an item template.
pub(crate) const TEMPLATE_TAG: &str = "template";

/// The attribute naming the collection an element repeats.
pub(crate) const ITEMS_ATTRIBUTE: &str = "acacia-items";

/// The attribute naming the template one record is projected through.
pub(crate) const ITEM_TEMPLATE_ATTRIBUTE: &str = "acacia-item-template";

/// The attribute a template's root declares its identity source on.
pub(crate) const ITEM_KEY_ATTRIBUTE: &str = "acacia-item-key";

/// The attribute configuring off-screen row buffering on a virtualized collection.
const OVERSCAN_ATTRIBUTE: &str = "acacia-overscan";

/// One declared item template, before its body is compiled.
#[derive(Clone, Debug)]
pub(crate) struct ItemTemplateDefinition {
    /// The name `acacia-item-template` names it by.
    pub(crate) name: String,
    /// The authored lines the `<template>` covers.
    pub(crate) range: UISourceRange,
    /// The source nodes its body is made of, in authored order.
    pub(crate) body: Vec<u32>,
}

/// Every item template a document declares.
#[derive(Debug, Default)]
pub(crate) struct ItemTemplateDefinitions {
    definitions: Vec<ItemTemplateDefinition>,
}

impl ItemTemplateDefinitions {
    /// Every definition, in the order the document declares them.
    pub(crate) fn all(&self) -> &[ItemTemplateDefinition] {
        &self.definitions
    }

    /// Where the template named `name` stands, when one does.
    pub(crate) fn position(&self, name: &str) -> Option<u32> {
        self.definitions
            .iter()
            .position(|definition| definition.name == name)
            .map(|index| index as u32)
    }
}

/// Read every `<template>` in `source`, reporting what is wrong with each.
///
/// Definitions are collected before anything is compiled, so `acacia-items` may
/// name a template declared below the element that repeats it.
pub(crate) fn collect_item_templates(
    source: &UISourceDocument,
    errors: &mut Vec<(UISourceRange, UICompileErrorKind)>,
) -> ItemTemplateDefinitions {
    let mut definitions = ItemTemplateDefinitions::default();
    for index in source.elements_by_tag(TEMPLATE_TAG) {
        let Some(node) = source.node(index) else {
            continue;
        };
        let Some(element) = node.element() else {
            continue;
        };
        let range = node.range();
        let Some(name) = identity(element, NAME_ATTRIBUTE, range, errors) else {
            continue;
        };
        if definitions.position(&name).is_some() {
            errors.push((range, UICompileErrorKind::DuplicateItemTemplate { name }));
            continue;
        }
        let body: Vec<u32> = node
            .children
            .iter()
            .copied()
            .filter(|child| source.node(*child).is_some_and(|child| child.element().is_some()))
            .collect();
        match body.len() {
            0 => {
                errors.push((range, UICompileErrorKind::EmptyItemTemplate { name }));
                continue;
            }
            1 => {}
            count => {
                errors.push((range, UICompileErrorKind::ItemTemplateHoldsMany { name, count }));
                continue;
            }
        }
        definitions
            .definitions
            .push(ItemTemplateDefinition { name, range, body });
    }
    definitions
}

impl DocumentBuilder<'_> {
    /// Compile every declared template's body, before the document's own.
    ///
    /// Templates come first in the node table so that an element writing
    /// `acacia-items` resolves the template it names by index rather than by a
    /// second pass, and so that a template's nodes exist whether or not any
    /// element projects them: the editor describes a template a document does
    /// not yet use, and a document that stops using one still compiles.
    pub(crate) fn compile_item_templates(&mut self, source: &UISourceDocument) {
        for position in 0..self.templates.all().len() {
            let definition = self.templates.all()[position].clone();
            let name = self.strings.intern(&definition.name);
            let index = self.item_templates.len() as u32;
            self.template = Some(index);
            let root = definition
                .body
                .first()
                .and_then(|child| self.compile_node(source, *child, None));
            self.template = None;
            let Some(root) = root else {
                continue;
            };
            self.require_item_key(source, &definition, root);
            self.item_templates.push(CompiledItemTemplate { name, root });
        }
    }

    /// A template's root says which record it stands for, and it says it the
    /// one way there is to say it.
    fn require_item_key(
        &mut self,
        source: &UISourceDocument,
        definition: &ItemTemplateDefinition,
        root: CompiledNodeId,
    ) {
        let declared = definition
            .body
            .first()
            .and_then(|child| source.node(*child))
            .and_then(|node| node.element())
            .and_then(|element| element.attribute(ITEM_KEY_ATTRIBUTE))
            .map(|value| self.substitute(value, definition.range));
        let range = self.range_of(root, definition.range);
        match declared {
            Some(value) if value == KEY_REFERENCE => {}
            Some(value) => self.error(range, UICompileErrorKind::InvalidItemKey { value }),
            None => self.error(
                range,
                UICompileErrorKind::MissingItemKey {
                    name: definition.name.clone(),
                },
            ),
        }
    }

    /// The authored lines a compiled node covers, falling back to `whole` for
    /// a node the source table does not reach.
    fn range_of(&self, node: CompiledNodeId, whole: UISourceRange) -> UISourceRange {
        self.source_ranges.get(node.value() as usize).copied().unwrap_or(whole)
    }

    /// Record the collection `element` projects, when it projects one.
    ///
    /// The two attributes are one statement: a collection with no template
    /// says what to repeat without saying what a record looks like, and a
    /// template with no collection says the reverse. Either alone is rejected
    /// rather than half-applied.
    pub(crate) fn record_collection_view(
        &mut self,
        element: &UISourceElement,
        id: CompiledNodeId,
        range: UISourceRange,
    ) {
        let items = element
            .attribute(ITEMS_ATTRIBUTE)
            .map(|value| self.substitute(value, range));
        let template = element
            .attribute(ITEM_TEMPLATE_ATTRIBUTE)
            .map(|value| self.substitute(value, range));
        let (Some(items), Some(template)) = (items.as_deref(), template.as_deref()) else {
            match (items.is_some(), template.is_some()) {
                (true, false) => self.error(range, UICompileErrorKind::MissingItemTemplate),
                (false, true) => self.error(range, UICompileErrorKind::MissingItems),
                _ => {}
            }
            return;
        };
        if self.template.is_some() {
            self.error(range, UICompileErrorKind::CollectionInsideTemplate);
            return;
        }
        if !is_authoring_identity(items) {
            self.error(
                range,
                UICompileErrorKind::InvalidCollectionName {
                    value: items.to_owned(),
                },
            );
            return;
        }
        let Some(position) = self.templates.position(template) else {
            self.error(
                range,
                UICompileErrorKind::UnknownItemTemplate {
                    name: template.to_owned(),
                },
            );
            return;
        };
        let collection = UiCollectionId::from_name(items);
        if element.tag == "select" {
            let root_tag = self.item_templates.get(position as usize).and_then(|template| {
                match &self.nodes[template.root.value() as usize].kind {
                    CompiledNodeKind::Element(node) => Some((template.root, self.strings.get(node.tag))),
                    CompiledNodeKind::Text(_) => None,
                }
            });
            match root_tag {
                Some((_, Some("option"))) => {}
                Some((root, Some("optgroup"))) => {
                    let mut keys = Vec::new();
                    self.validate_optgroup_children(root, range, &mut keys);
                }
                _ => {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidSelectOptions {
                            reason: "collection template root must be an option or optgroup".to_owned(),
                        },
                    );
                    return;
                }
            }
        } else if element.tag == "optgroup" {
            let is_option = self.item_templates.get(position as usize).is_some_and(|template| {
                matches!(&self.nodes[template.root.value() as usize].kind,
                CompiledNodeKind::Element(node) if self.strings.get(node.tag) == Some("option"))
            });
            if !is_option {
                self.error(
                    range,
                    UICompileErrorKind::InvalidSelectOptions {
                        reason: "optgroup collection template root must be an option".to_owned(),
                    },
                );
                return;
            }
        }
        let name = self.strings.intern(items);
        if let Some(known) = self
            .collection_views
            .iter()
            .find(|view| view.collection == collection && view.name != name)
        {
            let other = self.strings.get(known.name).unwrap_or_default().to_owned();
            self.error(
                range,
                UICompileErrorKind::CollectionNameCollision {
                    name: items.to_owned(),
                    other,
                },
            );
            return;
        }
        let overscan = self.collection_overscan(element, range);
        self.collection_views.push(CompiledCollectionView {
            element: id,
            collection,
            name,
            template: position,
            overscan,
        });
    }

    fn collection_overscan(&mut self, element: &UISourceElement, range: UISourceRange) -> Option<u32> {
        let overscan = element
            .attribute(OVERSCAN_ATTRIBUTE)
            .map(|value| self.substitute(value, range));
        if !matches!(element.tag.as_str(), "acacia-list-view" | "acacia-tree-view" | "table") {
            if overscan.is_some() {
                self.error(range, UICompileErrorKind::InvalidListLayout);
            }
            return None;
        }
        match overscan.as_deref().unwrap_or("2").parse::<u32>() {
            Ok(value) => Some(value),
            Err(_) => {
                self.error(range, UICompileErrorKind::InvalidListLayout);
                None
            }
        }
    }

    /// The field `name` names, declaring it when nothing has read it yet.
    ///
    /// One field name is one identity carrying one kind, for the same reason a
    /// binding name is: a record carries its fields by name, so two templates
    /// reading one name read one value and have to agree about what it is.
    pub(crate) fn item_field(
        &mut self,
        name: &str,
        kind: acacia_ui_core::compiled::CompiledBindingKind,
        range: UISourceRange,
    ) -> Option<UiCollectionFieldId> {
        let id = UiCollectionFieldId::from_name(name);
        let interned = self.strings.intern(name);
        let known = self
            .collection_fields
            .iter()
            .position(|field| field.id == id)
            .map(|index| self.collection_fields[index]);
        let Some(field) = known else {
            self.collection_fields
                .push(acacia_ui_core::compiled::CompiledCollectionField {
                    id,
                    name: interned,
                    kind,
                });
            return Some(id);
        };
        if field.name != interned {
            let other = self.strings.get(field.name).unwrap_or_default().to_owned();
            self.error(
                range,
                UICompileErrorKind::ItemFieldNameCollision {
                    name: name.to_owned(),
                    other,
                },
            );
            return None;
        }
        if field.kind != kind {
            self.error(
                range,
                UICompileErrorKind::ConflictingItemFieldKind {
                    name: name.to_owned(),
                    carries: field.kind.name(),
                    bound: kind.name(),
                },
            );
            return None;
        }
        Some(id)
    }
}
