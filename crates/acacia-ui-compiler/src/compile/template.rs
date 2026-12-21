//! Item templates: what a record looks like, compiled once.

use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use acacia_ui_core::node_document::{
    KEY_REFERENCE, UIBindingKind, UICollectionFieldDef, UICollectionViewDef, UIItemTemplateDef, UINodeKind,
};
use uuid::Uuid;

use crate::compile::component::{NAME_ATTRIBUTE, identity};
use crate::compile::{DocumentBuilder, is_authoring_identity};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceElement, UISourceRange};

pub(crate) const TEMPLATE_TAG: &str = "template";
pub(crate) const ITEMS_ATTRIBUTE: &str = "acacia-items";
pub(crate) const ITEM_TEMPLATE_ATTRIBUTE: &str = "acacia-item-template";
pub(crate) const ITEM_KEY_ATTRIBUTE: &str = "acacia-item-key";
const OVERSCAN_ATTRIBUTE: &str = "acacia-overscan";

#[derive(Clone, Debug)]
pub(crate) struct ItemTemplateDefinition {
    pub(crate) name: String,
    pub(crate) range: UISourceRange,
    pub(crate) body: Vec<u32>,
}

#[derive(Debug, Default)]
pub(crate) struct ItemTemplateDefinitions {
    definitions: Vec<ItemTemplateDefinition>,
}

impl ItemTemplateDefinitions {
    pub(crate) fn all(&self) -> &[ItemTemplateDefinition] {
        &self.definitions
    }

    pub(crate) fn position(&self, name: &str) -> Option<u32> {
        self.definitions
            .iter()
            .position(|definition| definition.name == name)
            .map(|index| index as u32)
    }
}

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
    pub(crate) fn compile_item_templates(&mut self, source: &UISourceDocument) {
        for position in 0..self.templates.all().len() {
            let definition = self.templates.all()[position].clone();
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
            self.item_templates.push(UIItemTemplateDef {
                name: definition.name,
                root,
            });
        }
    }

    fn require_item_key(&mut self, source: &UISourceDocument, definition: &ItemTemplateDefinition, root: Uuid) {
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

    fn range_of(&self, node: Uuid, whole: UISourceRange) -> UISourceRange {
        self.source_ranges.get(&node).copied().unwrap_or(whole)
    }

    pub(crate) fn record_collection_view(&mut self, element: &UISourceElement, id: Uuid, range: UISourceRange) {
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
        let collection = UICollectionId::from_name(items);
        if element.tag == "select" {
            let root_tag =
                self.item_templates
                    .get(position as usize)
                    .and_then(|template| match &self.node(template.root).kind {
                        UINodeKind::Element(node) => Some((template.root, node.tag.as_str())),
                        UINodeKind::Text(_) => None,
                    });
            match root_tag {
                Some((_, "option")) => {}
                Some((root, "optgroup")) => {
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
            let is_option = self.item_templates.get(position as usize).is_some_and(
                |template| matches!(&self.node(template.root).kind, UINodeKind::Element(node) if node.tag == "option"),
            );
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
        if let Some(known) = self
            .collection_views
            .iter()
            .find(|view| view.collection == collection && view.name != items)
        {
            let other = known.name.clone();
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
        self.collection_views.push(UICollectionViewDef {
            element: id,
            collection,
            name: items.to_owned(),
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

    pub(crate) fn item_field(
        &mut self,
        name: &str,
        kind: UIBindingKind,
        range: UISourceRange,
    ) -> Option<UICollectionFieldId> {
        let id = UICollectionFieldId::from_name(name);
        let known = self
            .collection_fields
            .iter()
            .position(|field| field.id == id)
            .map(|index| self.collection_fields[index].clone());
        let Some(field) = known else {
            self.collection_fields.push(UICollectionFieldDef {
                id,
                name: name.to_owned(),
                kind,
            });
            return Some(id);
        };
        if field.name != name {
            self.error(
                range,
                UICompileErrorKind::ItemFieldNameCollision {
                    name: name.to_owned(),
                    other: field.name,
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
