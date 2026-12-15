use acacia_ui_api::UIStateId;
use serde::{Deserialize, Deserializer, Serialize};

use super::{PseudoClass, PseudoElement};

/// Counts of ID, class, and type selectors in cascade order.
pub type Specificity = [usize; 3];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanonicalSelector {
    pub(super) compounds: Vec<Compound>,
    pub(super) pseudo: Option<PseudoElement>,
    pub(super) pseudo_states: Vec<Simple>,
    #[serde(skip)]
    specificity: Specificity,
}

pub(crate) enum SelectorKey<'a> {
    Id(&'a str),
    Class(&'a str),
    Tag(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Compound {
    pub simple: Vec<Simple>,
    pub relation: Option<Relation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Relation {
    Child,
    Descendant,
    NextSibling,
    LaterSibling,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Simple {
    Type(String),
    Universal,
    AnyNamespace,
    NoNamespace,
    Id(String),
    Class(String),
    Attribute {
        name: String,
        wildcard_namespace: bool,
        operation: AttributeOperation,
    },
    Root,
    Empty,
    Scope,
    Nth {
        kind: NthKind,
        a: i32,
        b: i32,
        function: bool,
    },
    State(PseudoClass),
    Not(Vec<CanonicalSelector>),
    Is(Vec<CanonicalSelector>),
    Where(Vec<CanonicalSelector>),
    Has(Vec<RelativeHas>),
    NthOf {
        kind: NthKind,
        a: i32,
        b: i32,
        of: Vec<CanonicalSelector>,
    },
    RelativeAnchor,
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RelativeHas {
    pub hint: HasHint,
    pub selector: CanonicalSelector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum HasHint {
    Subtree,
    Child,
    NextSibling,
    NextSiblingSubtree,
    Sibling,
    SiblingSubtree,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum AttributeOperation {
    Exists,
    Value {
        operator: AttributeOperator,
        value: String,
        case: AttributeCase,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum AttributeOperator {
    Equal,
    Includes,
    DashMatch,
    Prefix,
    Substring,
    Suffix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum AttributeCase {
    Sensitive,
    ExplicitSensitive,
    AsciiInsensitive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum NthKind {
    Child,
    LastChild,
    OnlyChild,
    OfType,
    LastOfType,
    OnlyOfType,
}

impl CanonicalSelector {
    pub(crate) fn reads_structure(&self) -> bool {
        self.compounds.iter().any(|compound| {
            matches!(compound.relation, Some(Relation::NextSibling | Relation::LaterSibling))
                || compound.simple.iter().any(|simple| match simple {
                    Simple::Root
                    | Simple::Scope
                    | Simple::Empty
                    | Simple::Nth { .. }
                    | Simple::NthOf { .. }
                    | Simple::Has(_) => true,
                    Simple::State(PseudoClass::FirstChild | PseudoClass::LastChild) => true,
                    Simple::Not(selectors) | Simple::Is(selectors) | Simple::Where(selectors) => {
                        selectors.iter().any(Self::reads_structure)
                    }
                    _ => false,
                })
        })
    }

    /// Whether this selector reads any element's `style` attribute, including
    /// inside functional pseudo-classes.
    pub fn reads_style_attribute(&self) -> bool {
        let mut reads = false;
        self.visit_attribute_reads(&mut |name| reads |= name == "style");
        reads
    }

    /// Every condition the selector holds at its top level, the ones written
    /// after its pseudo-element included.
    fn simple_selectors(&self) -> impl Iterator<Item = &Simple> {
        self.compounds
            .iter()
            .flat_map(|compound| &compound.simple)
            .chain(&self.pseudo_states)
    }

    pub(crate) fn visit_attribute_reads(&self, visit: &mut impl FnMut(&str)) {
        for simple in self.simple_selectors() {
            match simple {
                Simple::Attribute { name, .. } => visit(name),
                Simple::State(state) => {
                    for name in state.attribute_inputs() {
                        visit(name);
                    }
                }
                Simple::Not(selectors)
                | Simple::Is(selectors)
                | Simple::Where(selectors)
                | Simple::NthOf { of: selectors, .. } => {
                    for selector in selectors {
                        selector.visit_attribute_reads(visit);
                    }
                }
                Simple::Has(rels) => {
                    for rel in rels {
                        rel.selector.visit_attribute_reads(visit);
                    }
                }
                _ => {}
            }
        }
    }

    /// One necessary condition on the element itself, never on an ancestor
    /// or inside a negation. A selector without one stays in the unkeyed set.
    pub(crate) fn key(&self) -> Option<SelectorKey<'_>> {
        let simple = &self.compounds[0].simple;
        simple
            .iter()
            .find_map(|part| match part {
                Simple::Id(id) => Some(SelectorKey::Id(id)),
                _ => None,
            })
            .or_else(|| {
                simple.iter().find_map(|part| match part {
                    Simple::Class(class) => Some(SelectorKey::Class(class)),
                    _ => None,
                })
            })
            .or_else(|| {
                simple.iter().find_map(|part| match part {
                    Simple::Type(tag) => Some(SelectorKey::Tag(tag)),
                    _ => None,
                })
            })
    }

    pub(super) fn new(
        compounds: Vec<Compound>,
        pseudo: Option<PseudoElement>,
        pseudo_states: Vec<Simple>,
    ) -> Result<Self, &'static str> {
        if compounds.is_empty() {
            return Err("empty selector");
        }
        if pseudo.is_none() && !pseudo_states.is_empty() {
            return Err("pseudo states require a pseudo-element");
        }
        let mut specificity = [0, 0, usize::from(pseudo.is_some())];
        if let Some(slot) = pseudo {
            for state in &pseudo_states {
                let value = state.pseudo_specificity(slot).ok_or("invalid pseudo-element state")?;
                for (total, count) in specificity.iter_mut().zip(value) {
                    *total += count;
                }
            }
        }
        for (index, compound) in compounds.iter().enumerate() {
            if compound.simple.is_empty() || compound.relation.is_some() != (index + 1 < compounds.len()) {
                return Err("invalid selector compound");
            }
            for simple in &compound.simple {
                let value = match simple {
                    Simple::Type(name) | Simple::Id(name) | Simple::Class(name) if name.is_empty() => {
                        return Err("empty selector name");
                    }
                    Simple::Type(_) => [0, 0, 1],
                    Simple::Id(_) => [1, 0, 0],
                    Simple::Universal
                    | Simple::AnyNamespace
                    | Simple::NoNamespace
                    | Simple::RelativeAnchor
                    | Simple::Invalid(_) => [0; 3],
                    Simple::Not(nested) => {
                        if nested.is_empty() || nested.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid negation");
                        }
                        nested.iter().map(Self::specificity).max().unwrap_or_default()
                    }
                    Simple::Is(nested) => {
                        if nested.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid :is() selector");
                        }
                        nested.iter().map(Self::specificity).max().unwrap_or_default()
                    }
                    Simple::Where(nested) => {
                        if nested.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid :where() selector");
                        }
                        [0; 3]
                    }
                    Simple::Has(nested) => {
                        if nested.is_empty()
                            || nested.iter().any(|rel| {
                                rel.selector.pseudo.is_some()
                                    || rel
                                        .selector
                                        .compounds
                                        .last()
                                        .is_none_or(|c| c.simple.as_slice() != [Simple::RelativeAnchor])
                            })
                        {
                            return Err("invalid :has() selector");
                        }
                        nested
                            .iter()
                            .map(|rel| rel.selector.specificity())
                            .max()
                            .unwrap_or_default()
                    }
                    Simple::NthOf { of, .. } => {
                        if of.is_empty() || of.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid :nth-child(of) selector");
                        }
                        let [ids, classes, types] = of.iter().map(Self::specificity).max().unwrap_or_default();
                        [ids, classes + 1, types]
                    }
                    Simple::Attribute { name, .. } if name.is_empty() => {
                        return Err("empty attribute name");
                    }
                    _ => [0, 1, 0],
                };
                for (total, count) in specificity.iter_mut().zip(value) {
                    *total += count;
                }
            }
        }
        Ok(Self {
            compounds,
            pseudo,
            pseudo_states,
            specificity,
        })
    }

    pub fn specificity(&self) -> Specificity {
        self.specificity
    }

    /// The class this selector names when it names nothing else: one compound
    /// holding one class and no pseudo-element, as `.keyword` is.
    pub(crate) fn bare_class(&self) -> Option<&str> {
        match (self.compounds.as_slice(), self.pseudo) {
            ([Compound { simple, relation: None }], None) => match simple.as_slice() {
                [Simple::Class(class)] => Some(class),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        self.pseudo
    }

    pub(crate) fn collect_custom_states(&self, states: &mut Vec<UIStateId>) {
        for simple in self.simple_selectors() {
            match simple {
                Simple::State(PseudoClass::State(state)) if !states.contains(state) => states.push(*state),
                Simple::Not(nested) | Simple::Is(nested) | Simple::Where(nested) | Simple::NthOf { of: nested, .. } => {
                    for selector in nested {
                        selector.collect_custom_states(states);
                    }
                }
                Simple::Has(nested) => {
                    for rel in nested {
                        rel.selector.collect_custom_states(states);
                    }
                }
                _ => {}
            }
        }
    }
}

impl Simple {
    /// The specificity of a condition written after `slot`, or `None` when it
    /// may not follow that pseudo-element: user action pseudo-classes and
    /// logical combinations of them follow any one, and every pseudo-class
    /// follows an element-backed one.
    fn pseudo_specificity(&self, slot: PseudoElement) -> Option<Specificity> {
        use selectors::parser::PseudoElement as _;

        match self {
            Self::State(state) if state.interaction().is_some() || slot.parses_as_element_backed() => Some([0, 1, 0]),
            Self::Not(nested) | Self::Is(nested) | Self::Where(nested) => {
                let mut max = [0; 3];
                for selector in nested {
                    let [compound] = selector.compounds.as_slice() else {
                        return None;
                    };
                    for state in &compound.simple {
                        state.pseudo_specificity(slot)?;
                    }
                    max = max.max(selector.specificity());
                }
                Some(if matches!(self, Self::Where(_)) { [0; 3] } else { max })
            }
            Self::Invalid(_) => Some([0; 3]),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for CanonicalSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Data {
            compounds: Vec<Compound>,
            pseudo: Option<PseudoElement>,
            pseudo_states: Vec<Simple>,
        }
        let data = Data::deserialize(deserializer)?;
        Self::new(data.compounds, data.pseudo, data.pseudo_states).map_err(serde::de::Error::custom)
    }
}
