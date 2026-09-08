//! Item templates: what a record looks like, compiled once.
//!
//! A `<ui-template>` is read here and never reaches the document as a child of
//! anything. Its body is compiled once, as a subgraph the document's root does
//! not walk to, and an element that writes `data-items` names it rather than
//! holding it. That is the whole difference between a template and a component:
//! a component is expanded at compile time into the place it was used, and a
//! template is copied at run time, once per record.

use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};
use acacia_ui_core::compiled::{
    CompiledCollectionView, CompiledItemTemplate, CompiledNodeId, CompiledNodeKind, KEY_REFERENCE,
};

use crate::compile::component::{identity, NAME_ATTRIBUTE};
use crate::compile::{is_authoring_identity, DocumentBuilder};
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceElement, UiSourceRange};

/// The tag that declares an item template.
pub(crate) const TEMPLATE_TAG: &str = "ui-template";

/// The attribute naming the collection an element repeats.
pub(crate) const ITEMS_ATTRIBUTE: &str = "data-items";

/// The attribute naming the template one record is projected through.
pub(crate) const ITEM_TEMPLATE_ATTRIBUTE: &str = "data-item-template";

/// The attribute a template's root declares its identity source on.
pub(crate) const ITEM_KEY_ATTRIBUTE: &str = "data-item-key";

/// One declared item template, before its body is compiled.
#[derive(Clone, Debug)]
pub(crate) struct ItemTemplateDefinition {
    /// The name `data-item-template` names it by.
    pub(crate) name: String,
    /// The authored lines the `<ui-template>` covers.
    pub(crate) range: UiSourceRange,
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

/// Read every `<ui-template>` in `source`, reporting what is wrong with each.
///
/// Definitions are collected before anything is compiled, so `data-items` may
/// name a template declared below the element that repeats it.
pub(crate) fn collect_item_templates(
    source: &UiSourceDocument,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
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
            errors.push((range, UiCompileErrorKind::DuplicateItemTemplate { name }));
            continue;
        }
        let body: Vec<u32> = node
            .children
            .iter()
            .copied()
            .filter(|child| {
                source
                    .node(*child)
                    .is_some_and(|child| child.element().is_some())
            })
            .collect();
        match body.len() {
            0 => {
                errors.push((range, UiCompileErrorKind::EmptyItemTemplate { name }));
                continue;
            }
            1 => {}
            count => {
                errors.push((
                    range,
                    UiCompileErrorKind::ItemTemplateHoldsMany { name, count },
                ));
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
    /// `data-items` resolves the template it names by index rather than by a
    /// second pass, and so that a template's nodes exist whether or not any
    /// element projects them: the editor describes a template a document does
    /// not yet use, and a document that stops using one still compiles.
    pub(crate) fn compile_item_templates(&mut self, source: &UiSourceDocument) {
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
            self.item_templates
                .push(CompiledItemTemplate { name, root });
        }
    }

    /// A template's root says which record it stands for, and it says it the
    /// one way there is to say it.
    fn require_item_key(
        &mut self,
        source: &UiSourceDocument,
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
            Some(value) => self.error(range, UiCompileErrorKind::InvalidItemKey { value }),
            None => self.error(
                range,
                UiCompileErrorKind::MissingItemKey {
                    name: definition.name.clone(),
                },
            ),
        }
    }

    /// The authored lines a compiled node covers, falling back to `whole` for
    /// a node the source table does not reach.
    fn range_of(&self, node: CompiledNodeId, whole: UiSourceRange) -> UiSourceRange {
        self.lines
            .get(node.index() as usize)
            .map_or(whole, |line| UiSourceRange::line(*line))
    }

    /// Record the collection `element` projects, when it projects one.
    ///
    /// The two attributes are one statement: a collection with no template
    /// says what to repeat without saying what a record looks like, and a
    /// template with no collection says the reverse. Either alone is rejected
    /// rather than half-applied.
    pub(crate) fn record_collection_view(
        &mut self,
        element: &UiSourceElement,
        id: CompiledNodeId,
        range: UiSourceRange,
    ) {
        let items = element
            .attribute(ITEMS_ATTRIBUTE)
            .map(|value| self.substitute(value, range));
        let template = element
            .attribute(ITEM_TEMPLATE_ATTRIBUTE)
            .map(|value| self.substitute(value, range));
        let (Some(items), Some(template)) = (items.as_deref(), template.as_deref()) else {
            match (items.is_some(), template.is_some()) {
                (true, false) => self.error(range, UiCompileErrorKind::MissingItemTemplate),
                (false, true) => self.error(range, UiCompileErrorKind::MissingItems),
                _ => {}
            }
            return;
        };
        if self.template.is_some() {
            self.error(range, UiCompileErrorKind::CollectionInsideTemplate);
            return;
        }
        if !is_authoring_identity(items) {
            self.error(
                range,
                UiCompileErrorKind::InvalidCollectionName {
                    value: items.to_owned(),
                },
            );
            return;
        }
        let Some(position) = self.templates.position(template) else {
            self.error(
                range,
                UiCompileErrorKind::UnknownItemTemplate {
                    name: template.to_owned(),
                },
            );
            return;
        };
        let collection = UiCollectionId::from_name(items);
        if element.tag == "select" {
            let is_option = self
                .item_templates
                .get(position as usize)
                .is_some_and(|template| {
                    matches!(&self.nodes[template.root.index() as usize].kind,
                CompiledNodeKind::Element(node) if self.strings.get(node.tag) == Some("option"))
                });
            if !is_option {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidSelectOptions {
                        reason: "collection template root must be an option".to_owned(),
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
                UiCompileErrorKind::CollectionNameCollision {
                    name: items.to_owned(),
                    other,
                },
            );
            return;
        }
        let layout = self.collection_layout(element, range);
        self.collection_views.push(CompiledCollectionView {
            element: id,
            collection,
            name,
            template: position,
            layout,
        });
    }

    fn collection_layout(
        &mut self,
        element: &UiSourceElement,
        range: UiSourceRange,
    ) -> Option<acacia_ui_core::compiled::collection::CompiledListLayout> {
        use acacia_ui_core::compiled::collection::CompiledListLayout;
        let attributes = ["item-height", "estimated-item-height", "overscan"];
        if !matches!(
            element.tag.as_str(),
            "list-view" | "tree-view" | "table-view"
        ) {
            if attributes
                .iter()
                .any(|name| element.attribute(name).is_some())
            {
                self.error(range, UiCompileErrorKind::InvalidListLayout);
            }
            return None;
        }
        let values = attributes.map(|name| {
            element
                .attribute(name)
                .map(|value| self.substitute(value, range))
        });
        let parsed = (|| {
            if values[0].is_some() && values[1].is_some() {
                return None;
            }
            let overscan = values[2].as_deref().unwrap_or("2").parse::<u32>().ok()?;
            let layout = if let Some(height) = &values[0] {
                CompiledListLayout::Fixed {
                    height: height.parse().ok()?,
                    overscan,
                }
            } else {
                CompiledListLayout::Variable {
                    estimate: values[1].as_deref().unwrap_or("24").parse().ok()?,
                    overscan,
                }
            };
            layout.is_valid().then_some(layout)
        })();
        if parsed.is_none() {
            self.error(range, UiCompileErrorKind::InvalidListLayout);
        }
        parsed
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
        range: UiSourceRange,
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
                UiCompileErrorKind::ItemFieldNameCollision {
                    name: name.to_owned(),
                    other,
                },
            );
            return None;
        }
        if field.kind != kind {
            self.error(
                range,
                UiCompileErrorKind::ConflictingItemFieldKind {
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
