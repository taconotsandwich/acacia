use acacia_ui_api::UiStateId;
use serde::{Deserialize, Deserializer, Serialize};

use super::{PseudoClass, PseudoElement};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanonicalSelector {
    pub(super) compounds: Vec<Compound>,
    pub(super) pseudo: Option<PseudoElement>,
    pub(super) pseudo_states: Vec<PseudoClass>,
    #[serde(skip)]
    specificity: u32,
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
        self.compounds.iter().any(|compound| {
            compound.simple.iter().any(|simple| match simple {
                Simple::Attribute { name, .. } => name.eq_ignore_ascii_case("style"),
                Simple::Not(selectors)
                | Simple::Is(selectors)
                | Simple::Where(selectors)
                | Simple::NthOf { of: selectors, .. } => selectors.iter().any(Self::reads_style_attribute),
                Simple::Has(rels) => rels.iter().any(|rel| rel.selector.reads_style_attribute()),
                _ => false,
            })
        })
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
        pseudo_states: Vec<PseudoClass>,
    ) -> Result<Self, &'static str> {
        if compounds.is_empty() {
            return Err("empty selector");
        }
        if pseudo.is_none() && !pseudo_states.is_empty() {
            return Err("pseudo states require a pseudo-element");
        }
        if pseudo_states.iter().any(|state| state.interaction().is_none()) {
            return Err("invalid pseudo-element state");
        }
        let mut specificity = u32::from(pseudo.is_some());
        for _ in &pseudo_states {
            specificity = add_specificity(specificity, 1 << 10);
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
                    Simple::Type(_) => 1,
                    Simple::Id(_) => 1 << 20,
                    Simple::Universal
                    | Simple::AnyNamespace
                    | Simple::NoNamespace
                    | Simple::RelativeAnchor
                    | Simple::Invalid(_) => 0,
                    Simple::Not(nested) => {
                        if nested.is_empty() || nested.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid negation");
                        }
                        nested.iter().map(Self::specificity).max().unwrap_or(0)
                    }
                    Simple::Is(nested) => {
                        if nested.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid :is() selector");
                        }
                        nested.iter().map(Self::specificity).max().unwrap_or(0)
                    }
                    Simple::Where(nested) => {
                        if nested.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid :where() selector");
                        }
                        0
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
                        nested.iter().map(|rel| rel.selector.specificity()).max().unwrap_or(0)
                    }
                    Simple::NthOf { of, .. } => {
                        if of.is_empty() || of.iter().any(|selector| selector.pseudo.is_some()) {
                            return Err("invalid :nth-child(of) selector");
                        }
                        add_specificity(1 << 10, of.iter().map(Self::specificity).max().unwrap_or(0))
                    }
                    Simple::Attribute { name, .. } if name.is_empty() => {
                        return Err("empty attribute name");
                    }
                    _ => 1 << 10,
                };
                specificity = add_specificity(specificity, value);
            }
        }
        Ok(Self {
            compounds,
            pseudo,
            pseudo_states,
            specificity,
        })
    }

    pub fn specificity(&self) -> u32 {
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

    pub fn pseudo_states(&self) -> &[PseudoClass] {
        &self.pseudo_states
    }

    pub(crate) fn collect_custom_states(&self, states: &mut Vec<UiStateId>) {
        for simple in self.compounds.iter().flat_map(|compound| &compound.simple) {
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

fn add_specificity(left: u32, right: u32) -> u32 {
    [0, 10, 20].into_iter().fold(0, |result, shift| {
        result | ((((left >> shift) & 1023) + ((right >> shift) & 1023)).min(1023) << shift)
    })
}

impl<'de> Deserialize<'de> for CanonicalSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Data {
            compounds: Vec<Compound>,
            pseudo: Option<PseudoElement>,
            pseudo_states: Vec<PseudoClass>,
        }
        let data = Data::deserialize(deserializer)?;
        Self::new(data.compounds, data.pseudo, data.pseudo_states).map_err(serde::de::Error::custom)
    }
}
