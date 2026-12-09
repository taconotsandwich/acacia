use cssparser::Parser;
use selectors::SelectorList;
use selectors::attr::{AttrSelectorOperator, ParsedAttrSelectorOperation, ParsedCaseSensitivity};
use selectors::parser::{
    Combinator, Component, NthType, ParseRelative, RelativeSelector, RelativeSelectorMatchHint, Selector,
};

use super::canonical::*;
use super::{AcaciaSelector, SelectorParser};

pub(crate) fn parse_selectors<'i>(input: &mut Parser<'i>) -> Result<Vec<CanonicalSelector>, ()> {
    let parsed = SelectorList::parse(&SelectorParser, input, ParseRelative::No).map_err(|_| ())?;
    compile_list(parsed.slice())
}

fn compile_list(selectors: &[Selector<AcaciaSelector>]) -> Result<Vec<CanonicalSelector>, ()> {
    selectors.iter().map(compile_selector).collect()
}

fn nth_kind(ty: NthType) -> NthKind {
    match ty {
        NthType::Child => NthKind::Child,
        NthType::LastChild => NthKind::LastChild,
        NthType::OnlyChild => NthKind::OnlyChild,
        NthType::OfType => NthKind::OfType,
        NthType::LastOfType => NthKind::LastOfType,
        NthType::OnlyOfType => NthKind::OnlyOfType,
    }
}

fn compile_relative(rel: &RelativeSelector<AcaciaSelector>) -> Result<RelativeHas, ()> {
    let hint = match rel.match_hint {
        RelativeSelectorMatchHint::InSubtree => HasHint::Subtree,
        RelativeSelectorMatchHint::InChild => HasHint::Child,
        RelativeSelectorMatchHint::InNextSibling => HasHint::NextSibling,
        RelativeSelectorMatchHint::InNextSiblingSubtree => HasHint::NextSiblingSubtree,
        RelativeSelectorMatchHint::InSibling => HasHint::Sibling,
        RelativeSelectorMatchHint::InSiblingSubtree => HasHint::SiblingSubtree,
    };
    let selector = compile_selector(&rel.selector)?;
    Ok(RelativeHas { hint, selector })
}

fn compile_selector(selector: &Selector<AcaciaSelector>) -> Result<CanonicalSelector, ()> {
    let mut compounds = Vec::new();
    let mut simple = Vec::new();
    let mut pseudo = None;
    let mut pseudo_states = Vec::new();
    let mut in_pseudo = false;
    for component in selector.iter_raw_match_order() {
        let value = match component {
            Component::Combinator(Combinator::PseudoElement) => {
                in_pseudo = false;
                continue;
            }
            Component::Combinator(combinator) => {
                if in_pseudo {
                    return Err(());
                }
                let relation = match combinator {
                    Combinator::Child => Relation::Child,
                    Combinator::Descendant => Relation::Descendant,
                    Combinator::NextSibling => Relation::NextSibling,
                    Combinator::LaterSibling => Relation::LaterSibling,
                    _ => return Err(()),
                };
                if simple.is_empty() {
                    simple.push(Simple::Universal);
                }
                compounds.push(Compound {
                    simple: std::mem::take(&mut simple),
                    relation: Some(relation),
                });
                continue;
            }
            Component::PseudoElement(slot) => {
                pseudo = Some(*slot);
                in_pseudo = true;
                continue;
            }
            Component::NonTSPseudoClass(state) if in_pseudo => {
                pseudo_states.push(*state);
                continue;
            }
            _ if in_pseudo => return Err(()),
            Component::LocalName(name) => Simple::Type(name.name.as_str().to_ascii_lowercase()),
            Component::ID(name) => Simple::Id(name.as_str().to_owned()),
            Component::Class(name) => Simple::Class(name.as_str().to_owned()),
            Component::ExplicitUniversalType => Simple::Universal,
            Component::ExplicitAnyNamespace => Simple::AnyNamespace,
            Component::ExplicitNoNamespace => Simple::NoNamespace,
            Component::AttributeInNoNamespaceExists { local_name, .. } => Simple::Attribute {
                name: local_name.as_str().to_ascii_lowercase(),
                wildcard_namespace: false,
                operation: AttributeOperation::Exists,
            },
            Component::AttributeInNoNamespace {
                local_name,
                operator,
                value,
                case_sensitivity,
            } => Simple::Attribute {
                name: local_name.as_str().to_ascii_lowercase(),
                wildcard_namespace: false,
                operation: operation(*operator, value.as_ref(), *case_sensitivity),
            },
            Component::AttributeOther(attribute) => Simple::Attribute {
                name: attribute.local_name.as_str().to_ascii_lowercase(),
                wildcard_namespace: matches!(attribute.namespace, Some(selectors::attr::NamespaceConstraint::Any)),
                operation: match &attribute.operation {
                    ParsedAttrSelectorOperation::Exists => AttributeOperation::Exists,
                    ParsedAttrSelectorOperation::WithValue {
                        operator,
                        value,
                        case_sensitivity,
                    } => operation(*operator, value.as_ref(), *case_sensitivity),
                },
            },
            Component::Root => Simple::Root,
            Component::Empty => Simple::Empty,
            Component::Scope => Simple::Scope,
            Component::NonTSPseudoClass(state) => Simple::State(*state),
            Component::Nth(nth) => Simple::Nth {
                kind: nth_kind(nth.ty),
                a: nth.an_plus_b.0,
                b: nth.an_plus_b.1,
                function: nth.is_function,
            },
            Component::NthOf(nth_of) => {
                let nth = nth_of.nth_data();
                Simple::NthOf {
                    kind: nth_kind(nth.ty),
                    a: nth.an_plus_b.0,
                    b: nth.an_plus_b.1,
                    of: compile_list(nth_of.selectors())?,
                }
            }
            Component::Negation(nested) => Simple::Not(compile_list(nested.slice())?),
            Component::Is(nested) => Simple::Is(compile_list(nested.slice())?),
            Component::Where(nested) => Simple::Where(compile_list(nested.slice())?),
            Component::Has(nested) => Simple::Has(nested.iter().map(compile_relative).collect::<Result<_, _>>()?),
            Component::RelativeSelectorAnchor => Simple::RelativeAnchor,
            Component::Invalid(raw) => Simple::Invalid(raw.as_ref().clone()),
            _ => return Err(()),
        };
        simple.push(value);
    }
    if simple.is_empty() {
        simple.push(Simple::Universal);
    }
    compounds.push(Compound { simple, relation: None });
    let compiled = CanonicalSelector::new(compounds, pseudo, pseudo_states).map_err(|_| ())?;
    debug_assert_eq!(compiled.specificity(), selector.specificity());
    Ok(compiled)
}

fn operation(operator: AttrSelectorOperator, value: &str, case: ParsedCaseSensitivity) -> AttributeOperation {
    AttributeOperation::Value {
        operator: match operator {
            AttrSelectorOperator::Equal => AttributeOperator::Equal,
            AttrSelectorOperator::Includes => AttributeOperator::Includes,
            AttrSelectorOperator::DashMatch => AttributeOperator::DashMatch,
            AttrSelectorOperator::Prefix => AttributeOperator::Prefix,
            AttrSelectorOperator::Substring => AttributeOperator::Substring,
            AttrSelectorOperator::Suffix => AttributeOperator::Suffix,
        },
        value: value.to_owned(),
        case: match case {
            ParsedCaseSensitivity::AsciiCaseInsensitive => AttributeCase::AsciiInsensitive,
            ParsedCaseSensitivity::ExplicitCaseSensitive => AttributeCase::ExplicitSensitive,
            _ => AttributeCase::Sensitive,
        },
    }
}
