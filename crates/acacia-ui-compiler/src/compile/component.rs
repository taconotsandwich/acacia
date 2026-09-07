//! Component definitions: what an author declares, and what it expands into.
//!
//! `<ui-component>` and `<ui-param>` are read here and never reach the
//! compiled document. A `<ui-use>` is replaced by a copy of the component's
//! body with its parameters resolved, so a runtime mounts ordinary elements
//! and has no idea a component was written.

use crate::compile::elements::LOCAL_ID_ATTRIBUTE;
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceElement, UiSourceRange};

/// The tag that declares a component.
pub(crate) const COMPONENT_TAG: &str = "ui-component";

/// The tag that declares one of a component's parameters.
pub(crate) const PARAM_TAG: &str = "ui-param";

/// The tag that instantiates a component.
pub(crate) const USE_TAG: &str = "ui-use";

/// The tag that declares where a component holds projected content.
pub(crate) const SLOT_TAG: &str = "ui-slot";

/// The tag that supplies one slot's content at a use site.
pub(crate) const FILL_TAG: &str = "ui-fill";

/// The attribute naming a definition, a parameter or a slot.
pub(crate) const NAME_ATTRIBUTE: &str = "name";

/// The attribute naming the slot a `<ui-fill>` supplies.
pub(crate) const SLOT_ATTRIBUTE: &str = "slot";

/// The attribute naming the component a `<ui-use>` instantiates.
const COMPONENT_ATTRIBUTE: &str = "component";

/// The attribute declaring a parameter's type.
const TYPE_ATTRIBUTE: &str = "type";

/// The attribute declaring a parameter's default value.
const DEFAULT_ATTRIBUTE: &str = "default";

/// What a component parameter accepts.
///
/// The set is small on purpose: a parameter is substituted into authored text
/// and attribute values, so its type says what an author may write, not what
/// the runtime stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParamType {
    /// Any text.
    String,
    /// A finite decimal number.
    Number,
    /// `true` or `false`.
    Bool,
}

impl ParamType {
    /// Every type name, for a diagnostic that lists them.
    pub(crate) const NAMES: &'static str = "string, number, bool";

    /// The type `name` declares, or `None` when it names none.
    fn parse(name: &str) -> Option<Self> {
        match name {
            "string" => Some(Self::String),
            "number" => Some(Self::Number),
            "bool" => Some(Self::Bool),
            _ => None,
        }
    }

    /// This type's authored name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Bool => "bool",
        }
    }

    /// Whether `value` is a value of this type.
    pub(crate) fn accepts(self, value: &str) -> bool {
        match self {
            Self::String => true,
            Self::Number => value.parse::<f64>().is_ok_and(f64::is_finite),
            Self::Bool => matches!(value, "true" | "false"),
        }
    }
}

/// Whether `value` is a parameter name.
///
/// Narrower than an authoring identity: a parameter has no `-`, because
/// `$name` ends where its name does and `$tone-pressed` reads a parameter
/// `tone` followed by the text `-pressed`.
pub(crate) fn is_parameter_identity(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
}

/// One declared parameter.
#[derive(Clone, Debug)]
pub(crate) struct ComponentParam {
    /// The name a use site passes the value under, and `$name` reads.
    pub(crate) name: String,
    /// What the parameter accepts.
    pub(crate) param_type: ParamType,
    /// The value used when a use site passes none, or `None` when the
    /// parameter is required.
    pub(crate) default: Option<String>,
    /// The authored lines the `<ui-param>` covers.
    pub(crate) range: UiSourceRange,
}

/// One place a component holds the content its use site writes.
#[derive(Clone, Debug)]
pub(crate) struct ComponentSlot {
    /// The name a `<ui-fill slot>` supplies it by, or `None` for the default
    /// slot, which holds whatever a use site writes without naming a slot.
    pub(crate) name: Option<String>,
    /// The authored lines the `<ui-slot>` covers.
    pub(crate) range: UiSourceRange,
}

/// One component definition.
#[derive(Clone, Debug)]
pub(crate) struct ComponentDefinition {
    /// The name `<ui-use component>` names it by.
    pub(crate) name: String,
    /// The authored lines the `<ui-component>` covers.
    pub(crate) range: UiSourceRange,
    /// Its declared parameters, in authored order.
    pub(crate) params: Vec<ComponentParam>,
    /// The source nodes its body is made of, in authored order.
    pub(crate) body: Vec<u32>,
    /// The slots its body declares, in authored order.
    pub(crate) slots: Vec<ComponentSlot>,
}

impl ComponentDefinition {
    /// The parameter named `name`.
    pub(crate) fn param(&self, name: &str) -> Option<&ComponentParam> {
        self.params.iter().find(|param| param.name == name)
    }

    /// Whether the body declares the slot `name`.
    pub(crate) fn holds_slot(&self, name: &Option<String>) -> bool {
        self.slots.iter().any(|slot| slot.name == *name)
    }
}

/// Every component a document declares.
#[derive(Debug, Default)]
pub(crate) struct ComponentDefinitions {
    definitions: Vec<ComponentDefinition>,
}

impl ComponentDefinitions {
    /// Every definition, in the order the document declares them.
    pub(crate) fn all(&self) -> &[ComponentDefinition] {
        &self.definitions
    }

    /// The definition named `name`.
    pub(crate) fn get(&self, name: &str) -> Option<&ComponentDefinition> {
        self.definitions
            .iter()
            .find(|definition| definition.name == name)
    }
}

/// Read every `<ui-component>` in `source`, reporting what is wrong with each.
///
/// Definitions are collected before anything is compiled, so a component may
/// be used above the line it is declared on.
pub(crate) fn collect_definitions(
    source: &UiSourceDocument,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> ComponentDefinitions {
    let mut definitions = ComponentDefinitions::default();
    for index in source.elements_by_tag(COMPONENT_TAG) {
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
        if definitions.get(&name).is_some() {
            errors.push((range, UiCompileErrorKind::DuplicateComponent { name }));
            continue;
        }
        let (params, body) = split_body(source, index, errors);
        let slots = collect_slots(source, &body, &name, errors);
        definitions.definitions.push(ComponentDefinition {
            name,
            range,
            params,
            body,
            slots,
        });
    }
    report_stray_params(source, errors);
    report_stray_slots(source, errors);
    definitions
}

/// Every slot one component body declares.
///
/// A slot stands anywhere under the body, including inside a `<ui-fill>` the
/// body writes, which is how a component forwards its own content into
/// another. A definition nested in the body keeps its own slots.
fn collect_slots(
    source: &UiSourceDocument,
    body: &[u32],
    component: &str,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> Vec<ComponentSlot> {
    let mut slots: Vec<ComponentSlot> = Vec::new();
    let mut open: Vec<u32> = body.iter().rev().copied().collect();
    while let Some(index) = open.pop() {
        let Some(node) = source.node(index) else {
            continue;
        };
        let Some(element) = node.element() else {
            continue;
        };
        if element.tag == COMPONENT_TAG {
            continue;
        }
        open.extend(node.children.iter().rev().copied());
        if element.tag != SLOT_TAG {
            continue;
        }
        let range = node.range();
        let Some(name) = slot_identity(element, NAME_ATTRIBUTE, range, errors) else {
            continue;
        };
        if slots.iter().any(|slot| slot.name == name) {
            errors.push((
                range,
                UiCompileErrorKind::DuplicateSlot {
                    component: component.to_owned(),
                    name,
                },
            ));
            continue;
        }
        slots.push(ComponentSlot { name, range });
    }
    slots
}

/// The slot `element` names on `attribute`: a name, the default slot when it
/// names none, or `None` when what it names is no identity.
///
/// Silent: a definition's slots are read once, before anything is compiled, so
/// reporting again while a body expands would repeat the same message at every
/// use site.
pub(crate) fn slot_named(element: &UiSourceElement, attribute: &str) -> Option<Option<String>> {
    let value = element.attribute(attribute).unwrap_or_default();
    if value.is_empty() {
        return Some(None);
    }
    crate::compile::is_authoring_identity(value).then(|| Some(value.to_owned()))
}

/// The slot `element` names on `attribute`, reporting a name that is no
/// identity.
pub(crate) fn slot_identity(
    element: &UiSourceElement,
    attribute: &str,
    range: UiSourceRange,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> Option<Option<String>> {
    let named = slot_named(element, attribute);
    if named.is_none() {
        errors.push((
            range,
            UiCompileErrorKind::InvalidComponentName {
                attribute: attribute.to_owned(),
                value: element.attribute(attribute).unwrap_or_default().to_owned(),
            },
        ));
    }
    named
}

/// The declared identity of `element`, or the reason it has none.
pub(crate) fn identity(
    element: &UiSourceElement,
    attribute: &str,
    range: UiSourceRange,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> Option<String> {
    let value = element.attribute(attribute).unwrap_or_default();
    if value.is_empty() {
        errors.push((
            range,
            UiCompileErrorKind::MissingComponentName {
                tag: element.tag.clone(),
                attribute: attribute.to_owned(),
            },
        ));
        return None;
    }
    if !crate::compile::is_authoring_identity(value) {
        errors.push((
            range,
            UiCompileErrorKind::InvalidComponentName {
                attribute: attribute.to_owned(),
                value: value.to_owned(),
            },
        ));
        return None;
    }
    Some(value.to_owned())
}

/// Split a definition's children into its parameters and its body.
fn split_body(
    source: &UiSourceDocument,
    index: u32,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> (Vec<ComponentParam>, Vec<u32>) {
    let mut params: Vec<ComponentParam> = Vec::new();
    let mut body = Vec::new();
    let Some(node) = source.node(index) else {
        return (params, body);
    };
    for child in &node.children {
        let Some(child_node) = source.node(*child) else {
            continue;
        };
        let Some(element) = child_node.element() else {
            body.push(*child);
            continue;
        };
        if element.tag != PARAM_TAG {
            body.push(*child);
            continue;
        }
        if child_node.children.iter().any(|held| {
            source
                .node(*held)
                .is_some_and(|held| held.element().is_some())
        }) {
            errors.push((child_node.range(), UiCompileErrorKind::ParamHoldsContent));
            continue;
        }
        if let Some(param) = compile_param(element, child_node.range(), &params, errors) {
            params.push(param);
        }
    }
    (params, body)
}

/// Read one `<ui-param>`.
fn compile_param(
    element: &UiSourceElement,
    range: UiSourceRange,
    declared: &[ComponentParam],
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> Option<ComponentParam> {
    let name = element.attribute(NAME_ATTRIBUTE).unwrap_or_default();
    if name.is_empty() {
        errors.push((
            range,
            UiCompileErrorKind::MissingComponentName {
                tag: element.tag.clone(),
                attribute: NAME_ATTRIBUTE.to_owned(),
            },
        ));
        return None;
    }
    if !is_parameter_identity(name) {
        errors.push((
            range,
            UiCompileErrorKind::InvalidComponentParamName {
                value: name.to_owned(),
            },
        ));
        return None;
    }
    let name = name.to_owned();
    if declared.iter().any(|param| param.name == name) {
        errors.push((range, UiCompileErrorKind::DuplicateComponentParam { name }));
        return None;
    }
    let declared_type = element.attribute(TYPE_ATTRIBUTE).unwrap_or("string");
    let Some(param_type) = ParamType::parse(declared_type) else {
        errors.push((
            range,
            UiCompileErrorKind::UnknownComponentParamType {
                name,
                value: declared_type.to_owned(),
                available: ParamType::NAMES,
            },
        ));
        return None;
    };
    let default = element.attribute(DEFAULT_ATTRIBUTE).map(str::to_owned);
    if let Some(default) = &default {
        if !param_type.accepts(default) {
            errors.push((
                range,
                UiCompileErrorKind::InvalidComponentArgument {
                    name,
                    expected: param_type.name(),
                    value: default.clone(),
                },
            ));
            return None;
        }
    }
    Some(ComponentParam {
        name,
        param_type,
        default,
        range,
    })
}

/// Report every `<ui-param>` written where no definition can read it.
fn report_stray_params(
    source: &UiSourceDocument,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) {
    for index in source.elements_by_tag(PARAM_TAG) {
        let Some(node) = source.node(index) else {
            continue;
        };
        let inside_definition = node
            .parent
            .and_then(|parent| source.node(parent))
            .and_then(|parent| parent.element())
            .is_some_and(|parent| parent.tag == COMPONENT_TAG);
        if !inside_definition {
            errors.push((node.range(), UiCompileErrorKind::ParamOutsideComponent));
        }
    }
}

/// Report every `<ui-slot>` and `<ui-fill>` written where nothing reads it.
fn report_stray_slots(
    source: &UiSourceDocument,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) {
    for index in source.elements_by_tag(SLOT_TAG) {
        let Some(node) = source.node(index) else {
            continue;
        };
        if !stands_inside(source, node.parent, COMPONENT_TAG) {
            errors.push((node.range(), UiCompileErrorKind::SlotOutsideComponent));
        }
    }
    for index in source.elements_by_tag(FILL_TAG) {
        let Some(node) = source.node(index) else {
            continue;
        };
        let held = node
            .parent
            .and_then(|parent| source.node(parent))
            .and_then(|parent| parent.element())
            .is_some_and(|parent| parent.tag == USE_TAG);
        if !held {
            errors.push((node.range(), UiCompileErrorKind::FillOutsideInstance));
        }
    }
}

/// Whether `tag` stands at `index` or anywhere above it.
fn stands_inside(source: &UiSourceDocument, index: Option<u32>, tag: &str) -> bool {
    let mut next = index;
    while let Some(index) = next {
        let Some(node) = source.node(index) else {
            return false;
        };
        if node.element().is_some_and(|element| element.tag == tag) {
            return true;
        }
        next = node.parent;
    }
    false
}

/// The component a `<ui-use>` names, or the reason it names none.
pub(crate) fn used_component(
    element: &UiSourceElement,
    range: UiSourceRange,
    errors: &mut Vec<(UiSourceRange, UiCompileErrorKind)>,
) -> Option<String> {
    identity(element, COMPONENT_ATTRIBUTE, range, errors)
}

/// Whether `name` is an attribute that configures the `<ui-use>` itself rather
/// than passing a parameter.
///
/// A use site is addressed by the same authoring identity every other authored
/// element carries -- the manifest declares `data-acacia-id` on all of them --
/// so an editor can select the site and offer what its component takes. The
/// identity configures nothing the expansion reads and is not copied onto what
/// the site expands into, so it stays authoring's own name for the site.
pub(crate) fn is_use_attribute(name: &str) -> bool {
    name == COMPONENT_ATTRIBUTE || name == LOCAL_ID_ATTRIBUTE
}
