//! The controls an inspector offers for one authored document.
//!
//! A control is a presentation of something the engine already decided. What a
//! component takes, where it holds content, which elements a package declares,
//! what a binding may drive on an element, and what a style property accepts
//! are all answered by the compiler's description and the style registry; this
//! module only says how each of those is edited, and under which field the
//! edit applies. It decides nothing about what is authorable, so there is no
//! second grammar of tags, parameters or properties anywhere in the editor.
//!
//! Every control names the field [`edit_ui_element_field`] takes, and that
//! path splices the author's own bytes and accepts the result only if the
//! document still compiles. So applying a control is a source edit followed by
//! a recompile and a reimport; nothing here reaches a mounted document, and
//! nothing here can change one's topology.
//!
//! [`edit_ui_element_field`]: super::edit_ui_element_field

use acacia_ui_api::{
    UiAuthoringEntryKind, UiAuthoringManifest, UiAuthoringObligation, UiPropertyId,
};
use acacia_ui_compiler::{
    CompiledBindingKind, UiAuthoredElementRole, UiComponentDescription, UiDocumentDescription,
    UiSourceDocument, authored_element_role, binding_attribute,
};

use super::UiElementTemplateRegistry;
use crate::ui_style_properties::{UiEditorControl, ui_style_authoring_field};

/// The attribute a `<ui-use>` names the component it expands.
const COMPONENT_ATTRIBUTE: &str = "component";

/// The attribute a `<ui-fill>` names the slot it supplies.
const SLOT_ATTRIBUTE: &str = "slot";

/// How an author edits one value.
///
/// One vocabulary covers every control the inspector offers, because an author
/// editing a number does the same thing whether the number is a style length,
/// a component parameter or a bound slider value. Each variant is reached from
/// something the engine states: a style property's registry row, a component
/// parameter's declared type, or the kind a binding slot carries.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAuthoringControl {
    /// Free text.
    Text,
    /// One of a closed set of names, in declaration order.
    Keyword(Vec<String>),
    /// A CSS length or percentage.
    Length,
    /// A signed whole number.
    Integer,
    /// A real number within an inclusive range.
    Number { min: f32, max: f32 },
    /// An RGBA color.
    Color,
    /// True or false.
    Boolean,
    /// An asset reference.
    Asset,
    /// One key into a collection.
    CollectionKey,
    /// Several keys into a collection.
    CollectionKeys,
}

impl UiAuthoringControl {
    /// A real number with no range narrower than the type itself.
    const fn unranged_number() -> Self {
        Self::Number {
            min: f32::MIN,
            max: f32::MAX,
        }
    }
}

impl From<CompiledBindingKind> for UiAuthoringControl {
    fn from(kind: CompiledBindingKind) -> Self {
        match kind {
            CompiledBindingKind::Boolean => Self::Boolean,
            CompiledBindingKind::Integer => Self::Integer,
            CompiledBindingKind::Number => Self::unranged_number(),
            CompiledBindingKind::Text => Self::Text,
            CompiledBindingKind::Asset => Self::Asset,
            CompiledBindingKind::CollectionKey => Self::CollectionKey,
            CompiledBindingKind::CollectionKeys => Self::CollectionKeys,
        }
    }
}

/// What one control edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiControlSubject {
    /// A parameter the component this use site names declares. The value is
    /// the argument this use site passes.
    Parameter,
    /// A binding, on the facet it drives. The value is the name the binding
    /// reads, not the value that name carries.
    Binding(UiPropertyId),
}

/// One value an author edits on one element, and the edit that applies it.
#[derive(Clone, Debug, PartialEq)]
pub struct UiElementControl {
    /// What an inspector calls it.
    pub label: String,
    /// The field [`edit_ui_element_field`](super::edit_ui_element_field)
    /// applies it under.
    pub field: String,
    /// What it edits.
    pub subject: UiControlSubject,
    /// How it is edited.
    pub control: UiAuthoringControl,
    /// The value as authored, empty when the element carries none.
    pub value: String,
    /// The value used when the element carries none, when there is one.
    pub default: Option<String>,
    /// Whether the document fails to compile without a value.
    pub required: bool,
}

/// One place a component holds the content its use site writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiSlotControl {
    /// The name a `<ui-fill slot>` supplies it by, or `None` for the default
    /// slot, which holds whatever a use site writes without naming a slot.
    pub name: Option<String>,
    /// The source node supplying it at this use site: the `<ui-fill>` that
    /// names it, or the use site itself for a default slot it fills directly.
    /// `None` when nothing fills it and the component's own content stands.
    pub fill: Option<u32>,
}

/// One element a selected package declares, offered for insertion.
///
/// The tag is the key
/// [`insert_ui_element_template`](super::insert_ui_element_template) inserts
/// it under: a tag the registry carries chrome for is inserted with that
/// chrome, and every other tag is inserted bare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPackageElementControl {
    /// The tag an insertion writes.
    pub tag: String,
    /// The package that declares it, or `None` when the engine itself does.
    pub owner: Option<String>,
    /// Whether the registry carries authoring chrome -- a class, a style rule
    /// and starting text -- for this tag.
    pub templated: bool,
}

/// The typed controls `element` offers, parameters before bindings.
///
/// A `<ui-use>` offers one control per parameter the component it names
/// declares, so an author sees what the component takes rather than what this
/// use site happens to pass. Every element offers one control per binding it
/// can carry, which the engine decides from the tag and the authored selection
/// mode -- so the inspector offers exactly the bindings the compiler accepts.
pub fn ui_element_controls(
    description: &UiDocumentDescription,
    element: u32,
) -> Vec<UiElementControl> {
    let Some(described) = description.element(element) else {
        return Vec::new();
    };
    let mut controls = Vec::new();

    if let Some(component) = used_component(description, element) {
        for param in &component.params {
            let field = format!("attr:{}", param.name);
            controls.push(UiElementControl {
                label: label(&param.name),
                value: described
                    .attribute(&param.name)
                    .map(|attribute| attribute.value.clone())
                    .unwrap_or_default(),
                field,
                subject: UiControlSubject::Parameter,
                control: param_control(param.value_type),
                default: param.default.clone(),
                required: param.is_required(),
            });
        }
    }

    for (target, kind) in described.bindable() {
        let Some(attribute) = binding_attribute(target) else {
            continue;
        };
        controls.push(UiElementControl {
            label: label(attribute.trim_start_matches("data-bind-")),
            field: format!("attr:{attribute}"),
            subject: UiControlSubject::Binding(target),
            control: kind.into(),
            value: described
                .attribute(attribute)
                .map(|authored| authored.value.clone())
                .unwrap_or_default(),
            default: None,
            required: false,
        });
    }

    controls
}

/// The places the component `element` names holds content, and what supplies
/// each one here.
///
/// Empty for an element that is not a use site, or one naming a component the
/// document does not declare -- a slot is a place in a definition, so there is
/// nothing to offer until the definition is there to read.
pub fn ui_element_slots(description: &UiDocumentDescription, element: u32) -> Vec<UiSlotControl> {
    let Some(component) = used_component(description, element) else {
        return Vec::new();
    };
    component
        .slots
        .iter()
        .map(|slot| UiSlotControl {
            name: slot.name.clone(),
            fill: fill_for_slot(description.source(), element, slot.name.as_deref()),
        })
        .collect()
}

/// Every element the selected packages declare that an insertion can write,
/// in manifest order.
///
/// The manifest is the whole of what is offered: a build that selected no
/// package declaring a tag offers no control for it, a package that declares
/// one offers it without the editor being told about the package, and a
/// template the registry carries for a tag no selection declares is offered
/// nowhere. Only the elements that mount are among them -- the document's own
/// frame and the compiler's definitions are declared too, but writing one into
/// a body is not an insertion an author makes.
pub fn ui_package_element_controls(
    manifest: &UiAuthoringManifest,
    registry: &UiElementTemplateRegistry,
) -> Vec<UiPackageElementControl> {
    manifest
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Element)
        .filter(|entry| authored_element_role(entry.name()) == UiAuthoredElementRole::Mounted)
        .map(|entry| UiPackageElementControl {
            tag: entry.name().to_owned(),
            owner: match entry.obligation() {
                UiAuthoringObligation::Package { owner, .. } => Some(owner.as_str().to_owned()),
                UiAuthoringObligation::Core { .. } => None,
            },
            templated: registry.get(entry.name()).is_some(),
        })
        .collect()
}

/// The control the style property `css_name` is edited with, or `None` when
/// the engine implements no such property.
pub fn ui_style_property_control(css_name: &str) -> Option<UiAuthoringControl> {
    let field = ui_style_authoring_field(css_name)?;
    Some(match field.control() {
        UiEditorControl::Keyword => UiAuthoringControl::Keyword(
            field
                .keywords()
                .iter()
                .map(|word| (*word).to_owned())
                .collect(),
        ),
        UiEditorControl::Length => UiAuthoringControl::Length,
        UiEditorControl::Number { min, max } => UiAuthoringControl::Number { min, max },
        UiEditorControl::Integer => UiAuthoringControl::Integer,
        UiEditorControl::Color => UiAuthoringControl::Color,
        UiEditorControl::Text => UiAuthoringControl::Text,
    })
}

/// The component `element` expands, when it is a use site naming one the
/// document declares.
fn used_component(
    description: &UiDocumentDescription,
    element: u32,
) -> Option<&UiComponentDescription> {
    let named = description
        .element(element)?
        .attribute(COMPONENT_ATTRIBUTE)?
        .value
        .as_str();
    description
        .components()
        .iter()
        .find(|component| component.name == named)
}

/// The source node supplying one slot at `element`.
///
/// A named slot is supplied by the `<ui-fill>` child naming it. The default
/// slot is supplied by the use site itself, whenever it holds anything that is
/// not a fill for some other slot.
fn fill_for_slot(source: &UiSourceDocument, element: u32, slot: Option<&str>) -> Option<u32> {
    let children = source.node(element).map(|node| node.children.clone())?;
    match slot {
        Some(name) => children.into_iter().find(|child| {
            source
                .node(*child)
                .and_then(|node| node.element())
                .is_some_and(|fill| {
                    fill.tag == "ui-fill" && fill.attribute(SLOT_ATTRIBUTE) == Some(name)
                })
        }),
        None => children
            .iter()
            .any(|child| {
                source
                    .node(*child)
                    .is_some_and(|node| match node.element() {
                        Some(fill) => fill.tag != "ui-fill",
                        None => node.text().is_some_and(|text| !text.trim().is_empty()),
                    })
            })
            .then_some(element),
    }
}

/// The control a parameter of this declared type is edited with.
fn param_control(value_type: &str) -> UiAuthoringControl {
    match value_type {
        "number" => UiAuthoringControl::unranged_number(),
        "bool" => UiAuthoringControl::Boolean,
        _ => UiAuthoringControl::Text,
    }
}

/// A hyphenated authored name as an inspector spells it, so a label can never
/// name something other than the field it writes.
fn label(name: &str) -> String {
    let mut label = String::with_capacity(name.len());
    for word in name.split(['-', '_']) {
        if !label.is_empty() {
            label.push(' ');
        }
        let mut characters = word.chars();
        if let Some(first) = characters.next() {
            label.extend(first.to_uppercase());
            label.push_str(characters.as_str());
        }
    }
    label
}

#[cfg(test)]
#[path = "../tests/ui_document/controls.rs"]
mod tests;
