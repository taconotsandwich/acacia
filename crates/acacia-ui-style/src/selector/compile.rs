use cssparser::Parser;
use selectors::attr::{AttrSelectorOperator, ParsedAttrSelectorOperation, ParsedCaseSensitivity};
use selectors::parser::{Combinator, Component, NthType, ParseRelative, Selector};
use selectors::SelectorList;

use super::canonical::*;
use super::{AcaciaSelector, SelectorParser};

pub(crate) fn parse_selectors<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<CanonicalSelector>, ()> {
    let parsed = SelectorList::parse(&SelectorParser, input, ParseRelative::No).map_err(|_| ())?;
    parsed.slice().iter().map(compile_selector).collect()
}

fn compile_selector(selector: &Selector<AcaciaSelector>) -> Result<CanonicalSelector, ()> {
    let mut compounds = Vec::new();
    let mut simple = Vec::new();
    let mut pseudo = None;
    for component in selector.iter_raw_match_order() {
        let value = match component {
            Component::Combinator(Combinator::PseudoElement) => continue,
            Component::Combinator(combinator) => {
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
                continue;
            }
            Component::LocalName(name) => Simple::Type(name.name.as_str().to_owned()),
            Component::ID(name) => Simple::Id(name.as_str().to_owned()),
            Component::Class(name) => Simple::Class(name.as_str().to_owned()),
            Component::ExplicitUniversalType => Simple::Universal,
            Component::ExplicitAnyNamespace => Simple::AnyNamespace,
            Component::ExplicitNoNamespace => Simple::NoNamespace,
            Component::AttributeInNoNamespaceExists { local_name, .. } => Simple::Attribute {
                name: local_name.as_str().to_owned(),
                wildcard_namespace: false,
                operation: AttributeOperation::Exists,
            },
            Component::AttributeInNoNamespace {
                local_name,
                operator,
                value,
                case_sensitivity,
            } => Simple::Attribute {
                name: local_name.as_str().to_owned(),
                wildcard_namespace: false,
                operation: operation(*operator, value.as_ref(), *case_sensitivity),
            },
            Component::AttributeOther(attribute) => Simple::Attribute {
                name: attribute.local_name.as_str().to_owned(),
                wildcard_namespace: matches!(
                    attribute.namespace,
                    Some(selectors::attr::NamespaceConstraint::Any)
                ),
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
                kind: match nth.ty {
                    NthType::Child => NthKind::Child,
                    NthType::LastChild => NthKind::LastChild,
                    NthType::OnlyChild => NthKind::OnlyChild,
                    NthType::OfType => NthKind::OfType,
                    NthType::LastOfType => NthKind::LastOfType,
                    NthType::OnlyOfType => NthKind::OnlyOfType,
                },
                a: nth.an_plus_b.0,
                b: nth.an_plus_b.1,
                function: nth.is_function,
            },
            Component::Negation(nested) => Simple::Not(
                nested
                    .slice()
                    .iter()
                    .map(compile_selector)
                    .collect::<Result<_, _>>()?,
            ),
            _ => return Err(()),
        };
        simple.push(value);
    }
    if simple.is_empty() {
        simple.push(Simple::Universal);
    }
    compounds.push(Compound {
        simple,
        relation: None,
    });
    let compiled = CanonicalSelector::new(compounds, pseudo).map_err(|_| ())?;
    debug_assert_eq!(compiled.specificity(), selector.specificity());
    Ok(compiled)
}

fn operation(
    operator: AttrSelectorOperator,
    value: &str,
    case: ParsedCaseSensitivity,
) -> AttributeOperation {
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
