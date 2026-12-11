//! What one authored document offers an author.
//!
//! A description is the compiler's answer to every semantic question about a
//! document: which elements exist and what the manifest says they are, which
//! attributes carry an identity or drive a binding, what each component
//! declares, which packages the document needs, and what is wrong with it.
//! Nothing else reads the markup to find out, so there is no second idea of
//! what a tag or an attribute means anywhere in the engine.
//!
//! A document that does not compile is described all the same. The editor
//! shows an author what they wrote while the diagnostics say what to fix, so
//! the description is drawn from the source and the manifest rather than from
//! a compiled document that may not exist.

use acacia_ui_api::{
    SELECTION_MODE_ATTRIBUTE, UiAuthoringEntryId, UiAuthoringEntryKind, UiAuthoringManifest, UiAuthoringObligation,
    UiBindingId, UiPropertyId, UiSelectionMode,
};
use acacia_ui_core::authoring::BIND_STYLE_ATTRIBUTE;
use acacia_ui_core::compiled::{
    CompiledBindingKind, CompiledBindingSurface, binding_attribute, binding_attributes, bound_property,
};
use acacia_ui_core::{UiAuthoredElementRole, authored_element_role};

use crate::compile::binding::{is_custom_property_name, is_style_binding_slot_name};
use crate::compile::compile_ui_source;
use crate::compile::component::{ComponentDefinition, ComponentDefinitions, collect_definitions};
use crate::diagnostic::UiCompileError;
use crate::source::{LOCAL_ID_ATTRIBUTE, UiSourceDocument, UiSourceElement, UiSourceRange, parse_ui_source};

/// Describe the document authored at `document`.
///
/// The markup is parsed once and compiled from that parse, so the description
/// and the diagnostics describe the same tree.
pub fn describe_ui_document(document: &str, markup: &str, manifest: &UiAuthoringManifest) -> UiDocumentDescription {
    let source = parse_ui_source(markup);
    describe_ui_source(document, source, manifest)
}

/// Describe a resolved composition, including its imported declarations.
pub fn describe_ui_source(
    document: &str,
    source: UiSourceDocument,
    manifest: &UiAuthoringManifest,
) -> UiDocumentDescription {
    let diagnostics = compile_ui_source(document, &source, manifest)
        .err()
        .map(|errors| errors.errors().to_vec())
        .unwrap_or_default();
    let definitions = collect_definitions(&source, &mut Vec::new());
    let elements = describe_elements(&source, manifest, &definitions);
    let bindings = describe_bindings(&elements);
    let packages = describe_packages(manifest, &elements);
    let components = definitions.all().iter().map(describe_component).collect();
    UiDocumentDescription {
        document: document.to_owned(),
        source,
        elements,
        components,
        bindings,
        packages,
        diagnostics,
    }
}

/// Everything the compiler knows about one authored document.
#[derive(Clone, Debug)]
pub struct UiDocumentDescription {
    document: String,
    source: UiSourceDocument,
    elements: Vec<UiElementDescription>,
    components: Vec<UiComponentDescription>,
    bindings: Vec<UiBindingDescription>,
    packages: Vec<UiPackageDescription>,
    diagnostics: Vec<UiCompileError>,
}

impl UiDocumentDescription {
    /// What the diagnostics call this document.
    pub fn document(&self) -> &str {
        &self.document
    }

    /// The authored tree this description was drawn from.
    pub fn source(&self) -> &UiSourceDocument {
        &self.source
    }

    /// Every authored element, in document order.
    pub fn elements(&self) -> &[UiElementDescription] {
        &self.elements
    }

    /// The element at source node `index`.
    pub fn element(&self, index: u32) -> Option<&UiElementDescription> {
        self.elements.iter().find(|element| element.source == index)
    }

    /// The entry document's element carrying the authoring identity `name`.
    pub fn element_by_identity(&self, name: &str) -> Option<&UiElementDescription> {
        self.elements
            .iter()
            .find(|element| element.range.document == 0 && element.identity.as_deref() == Some(name))
    }

    /// Every component the document declares, in authored order.
    pub fn components(&self) -> &[UiComponentDescription] {
        &self.components
    }

    /// Every binding the document authors, in document order.
    pub fn bindings(&self) -> &[UiBindingDescription] {
        &self.bindings
    }

    /// Every package the document needs, in the order first needed.
    pub fn packages(&self) -> &[UiPackageDescription] {
        &self.packages
    }

    /// What is wrong with the document, in the order the compiler found it.
    pub fn diagnostics(&self) -> &[UiCompileError] {
        &self.diagnostics
    }

    /// Whether the document compiles as written.
    pub fn compiles(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// One authored element, as the manifest describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiElementDescription {
    /// The node in the authored tree this describes.
    pub source: u32,
    /// The tag the author wrote, lowercased by the parser.
    pub tag: String,
    /// The authored lines it covers.
    pub range: UiSourceRange,
    /// What the engine does with it.
    pub role: UiAuthoredElementRole,
    /// The manifest entry declaring it, or `None` when no selected package
    /// declares the tag at all.
    pub declared: Option<UiAuthoringEntryId>,
    /// The package that owns it, or `None` when the engine itself does.
    pub owner: Option<String>,
    /// The authoring identity it carries, when it carries one.
    pub identity: Option<String>,
    /// Its authored attributes, in source order.
    pub attributes: Vec<UiAttributeDescription>,
}

impl UiElementDescription {
    /// Whether a selected package declares this tag.
    pub fn is_declared(&self) -> bool {
        self.declared.is_some()
    }

    /// Whether this element carries an authoring identity, meaning it is an
    /// element an author selects, styles and edits rather than part of the
    /// document's own frame.
    pub fn takes_identity(&self) -> bool {
        self.role != UiAuthoredElementRole::Document
    }

    /// The attribute named `name`.
    pub fn attribute(&self, name: &str) -> Option<&UiAttributeDescription> {
        self.attributes.iter().find(|attribute| attribute.name == name)
    }

    /// What this element offers a binding: its tag, and the selection its
    /// authored `aria-multiselectable` or `multiple` declares.
    pub fn binding_surface(&self) -> CompiledBindingSurface<'_> {
        CompiledBindingSurface {
            input_type: self.attribute("type").map(|attribute| attribute.value.as_str()),
            tag: &self.tag,
            selection_mode: UiSelectionMode::for_element(
                &self.tag,
                self.attribute(SELECTION_MODE_ATTRIBUTE)
                    .map(|attribute| attribute.value.as_str()),
                self.attribute("multiple").map(|attribute| attribute.value.as_str()),
            ),
        }
    }

    /// Every binding this element can carry, with the kind of value each one
    /// drives, in property id order.
    ///
    /// The engine decides this from the tag and the selection mode, so an
    /// editor that offers exactly these offers nothing the compiler would
    /// reject and hides nothing it would accept.
    pub fn bindable(&self) -> Vec<(UiPropertyId, CompiledBindingKind)> {
        let surface = self.binding_surface();
        binding_attributes()
            .filter_map(|(target, _)| Some((target, surface.kind_of(target)?)))
            .collect()
    }
}

/// One authored attribute, and what the engine reads it as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiAttributeDescription {
    /// The attribute name the author wrote.
    pub name: String,
    /// The value as written, before parameter substitution.
    pub value: String,
    /// What the engine reads it as.
    pub role: UiAttributeRole,
    /// The manifest entry declaring it, or `None` when no selected package
    /// declares the name.
    pub declared: Option<UiAuthoringEntryId>,
}

/// What an authored attribute is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAttributeRole {
    /// The authoring identity: the name every other surface addresses the
    /// element by, and the one attribute an editor never rewrites freely.
    Identity,
    /// A binding attribute, naming the facet it drives.
    Binding(UiPropertyId),
    /// An `acacia-bind-style` attribute binding inline custom properties.
    StyleBinding,
    /// Anything else an author writes.
    Authored,
}

/// What one authored binding drives on its element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiBindingTargetDescription {
    /// A typed state or control property.
    Property(UiPropertyId),
    /// A custom property declared in the element's `style` attribute.
    CustomProperty(String),
}

/// One component definition, as an author declared it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiComponentDescription {
    /// The custom tag name a use site instantiates it by.
    pub name: String,
    /// The authored lines the definition covers.
    pub range: UiSourceRange,
    /// Its parameters, in authored order.
    pub params: Vec<UiComponentParamDescription>,
    /// The places it holds projected content, in authored order.
    pub slots: Vec<UiComponentSlotDescription>,
}

/// One parameter a component declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiComponentParamDescription {
    /// The name a use site passes the value under.
    pub name: String,
    /// The authored type name: what a use site may write.
    pub value_type: &'static str,
    /// The value used when a use site passes none.
    pub default: Option<String>,
    /// The authored lines the `<acacia-param>` covers.
    pub range: UiSourceRange,
}

impl UiComponentParamDescription {
    /// Whether every use site has to supply this parameter.
    pub fn is_required(&self) -> bool {
        self.default.is_none()
    }
}

/// One place a component holds the content its use site writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiComponentSlotDescription {
    /// The name a `slot` attribute supplies it by, or `None` for the default
    /// slot.
    pub name: Option<String>,
    /// The authored lines the `<slot>` covers.
    pub range: UiSourceRange,
}

/// One binding an element authors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiBindingDescription {
    /// The name as written, before parameter substitution.
    pub name: String,
    /// The identity that name derives, which is what a writer addresses.
    pub id: UiBindingId,
    /// The attribute that declared it.
    pub attribute: &'static str,
    /// The property or inline custom property it drives.
    pub target: UiBindingTargetDescription,
    /// What the slot carries on this element, or `None` when the element
    /// offers the target nothing to drive and the document is rejected.
    pub kind: Option<CompiledBindingKind>,
    /// The source node of the element that authored it.
    pub element: u32,
    /// The authored lines that element covers.
    pub range: UiSourceRange,
}

/// One package a document needs, and what it needs from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPackageDescription {
    /// The package's owner key.
    pub owner: String,
    /// The schema version the package declares.
    pub schema_version: u32,
    /// The runtime extension a mount has to have loaded, when it declares one.
    pub runtime_extension: Option<String>,
    /// The source nodes of the elements the package owns, in document order.
    pub elements: Vec<u32>,
}

/// Describe every element the author wrote.
fn describe_elements(
    source: &UiSourceDocument,
    manifest: &UiAuthoringManifest,
    components: &ComponentDefinitions,
) -> Vec<UiElementDescription> {
    let mut described = Vec::new();
    for index in 0..source.nodes().len() as u32 {
        // The parser's own document node stands above the authored `<html>`
        // and holds nothing an author wrote, and a comment keeps a nameless
        // slot so handles stay stable. Neither is an element to describe.
        if index == source.root() {
            continue;
        }
        let Some(node) = source.node(index) else {
            continue;
        };
        let Some(element) = node.element() else {
            continue;
        };
        if element.tag.is_empty() {
            continue;
        }
        let entry = manifest.entry(UiAuthoringEntryKind::Element, &element.tag);
        let owner = entry.and_then(|entry| match entry.obligation() {
            UiAuthoringObligation::Package { owner, .. } => Some(owner.as_str().to_owned()),
            UiAuthoringObligation::Core { .. } => None,
        });
        let role = if components.contains(&element.tag) {
            UiAuthoredElementRole::Definition
        } else {
            authored_element_role(&element.tag)
        };
        described.push(UiElementDescription {
            source: index,
            tag: element.tag.clone(),
            range: node.range(),
            role,
            declared: entry.map(|entry| entry.id()),
            owner,
            identity: element
                .attribute(LOCAL_ID_ATTRIBUTE)
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
            attributes: describe_attributes(element, manifest),
        });
    }
    described
}

/// Describe every attribute one element carries.
fn describe_attributes(element: &UiSourceElement, manifest: &UiAuthoringManifest) -> Vec<UiAttributeDescription> {
    element
        .attributes
        .iter()
        .map(|(name, value)| UiAttributeDescription {
            name: name.clone(),
            value: value.clone(),
            role: match bound_property(name) {
                Some(target) => UiAttributeRole::Binding(target),
                None if name == BIND_STYLE_ATTRIBUTE => UiAttributeRole::StyleBinding,
                None if name == LOCAL_ID_ATTRIBUTE => UiAttributeRole::Identity,
                None => UiAttributeRole::Authored,
            },
            declared: manifest
                .entry(UiAuthoringEntryKind::Attribute, name)
                .map(|entry| entry.id()),
        })
        .collect()
}

/// Describe every binding the described elements author.
fn describe_bindings(elements: &[UiElementDescription]) -> Vec<UiBindingDescription> {
    let mut described = Vec::new();
    for element in elements {
        let surface = element.binding_surface();
        for attribute in &element.attributes {
            match attribute.role {
                UiAttributeRole::Binding(target) => {
                    let Some(spelling) = binding_attribute(target) else {
                        continue;
                    };
                    let kind = surface.kind_of(target);
                    let slot_name = if kind == Some(CompiledBindingKind::Boolean) {
                        attribute.value.strip_prefix('!').unwrap_or(&attribute.value)
                    } else {
                        attribute.value.as_str()
                    };
                    described.push(UiBindingDescription {
                        name: slot_name.to_owned(),
                        id: UiBindingId::from_name(slot_name),
                        attribute: spelling,
                        target: UiBindingTargetDescription::Property(target),
                        kind,
                        element: element.source,
                        range: element.range,
                    });
                }
                UiAttributeRole::StyleBinding => {
                    let inline_decls = element
                        .attribute("style")
                        .map(|style| acacia_ui_style::parse_inline_style(&style.value))
                        .unwrap_or_default();
                    let trimmed = attribute.value.trim();
                    let body = trimmed.strip_suffix(';').unwrap_or(trimmed);
                    for raw_entry in body.split(';') {
                        let entry = raw_entry.trim();
                        let Some((raw_prop, raw_source)) = entry.split_once(':') else {
                            continue;
                        };
                        let prop = raw_prop.trim();
                        let source = raw_source.trim();
                        if !is_custom_property_name(prop) || source.is_empty() {
                            continue;
                        }
                        let matches = inline_decls
                            .iter()
                            .filter(|decl| decl.value.custom_property() == Some(prop))
                            .count();
                        let valid_source = is_style_binding_slot_name(source)
                            || source
                                .strip_prefix(acacia_ui_core::compiled::ITEM_REFERENCE)
                                .and_then(|rest| rest.strip_prefix('.'))
                                .is_some_and(crate::compile::is_authoring_identity);
                        let kind = (matches == 1 && valid_source).then_some(CompiledBindingKind::Number);
                        described.push(UiBindingDescription {
                            name: source.to_owned(),
                            id: UiBindingId::from_name(source),
                            attribute: BIND_STYLE_ATTRIBUTE,
                            target: UiBindingTargetDescription::CustomProperty(prop.to_owned()),
                            kind,
                            element: element.source,
                            range: element.range,
                        });
                    }
                }
                UiAttributeRole::Identity | UiAttributeRole::Authored => {}
            }
        }
    }
    described
}

/// Describe every package the described elements need.
fn describe_packages(manifest: &UiAuthoringManifest, elements: &[UiElementDescription]) -> Vec<UiPackageDescription> {
    let mut described: Vec<UiPackageDescription> = Vec::new();
    for element in elements {
        let Some(owner) = element.owner.as_deref() else {
            continue;
        };
        if let Some(known) = described.iter_mut().find(|known| known.owner == owner) {
            known.elements.push(element.source);
            continue;
        }
        let Some(package) = manifest
            .packages()
            .iter()
            .find(|package| package.owner().as_str() == owner)
        else {
            continue;
        };
        described.push(UiPackageDescription {
            owner: owner.to_owned(),
            schema_version: package.schema_version(),
            runtime_extension: package.runtime_extension().map(|key| key.as_str().to_owned()),
            elements: vec![element.source],
        });
    }
    described
}

/// Describe one component definition.
fn describe_component(definition: &ComponentDefinition) -> UiComponentDescription {
    UiComponentDescription {
        name: definition.name.clone(),
        range: definition.range,
        params: definition
            .params
            .iter()
            .map(|param| UiComponentParamDescription {
                name: param.name.clone(),
                value_type: param.param_type.name(),
                default: param.default.clone(),
                range: param.range,
            })
            .collect(),
        slots: definition
            .slots
            .iter()
            .map(|slot| UiComponentSlotDescription {
                name: slot.name.clone(),
                range: slot.range,
            })
            .collect(),
    }
}

#[cfg(test)]
#[path = "tests/descriptor/mod.rs"]
mod tests;
