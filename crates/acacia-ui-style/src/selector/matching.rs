use super::canonical::*;
use super::{DomAccess, PseudoClass, PseudoElement};
use crate::pseudo::PseudoState;

impl CanonicalSelector {
    pub fn matches(&self, dom: &dyn DomAccess, node: u32) -> bool {
        self.matches_pseudo(dom, node, None)
    }

    pub fn matches_in(&self, dom: &dyn DomAccess, node: u32, scope: u32) -> bool {
        self.pseudo.is_none() && self.matches_compound(dom, node, 0, Some(scope))
    }

    pub(crate) fn matches_pseudo(
        &self,
        dom: &dyn DomAccess,
        node: u32,
        pseudo: Option<PseudoElement>,
    ) -> bool {
        self.pseudo == pseudo && self.matches_compound(dom, node, 0, None)
    }

    fn matches_compound(
        &self,
        dom: &dyn DomAccess,
        node: u32,
        index: usize,
        scope: Option<u32>,
    ) -> bool {
        let compound = &self.compounds[index];
        if !compound
            .simple
            .iter()
            .all(|simple| simple.matches(dom, node, scope))
        {
            return false;
        }
        let Some(relation) = compound.relation else {
            return true;
        };
        let mut candidate = match relation {
            Relation::Child | Relation::Descendant => dom.parent_idx(node),
            Relation::NextSibling | Relation::LaterSibling => previous_sibling(dom, node),
        };
        while let Some(node) = candidate {
            if self.matches_compound(dom, node, index + 1, scope) {
                return true;
            }
            candidate = match relation {
                Relation::Descendant => dom.parent_idx(node),
                Relation::LaterSibling => previous_sibling(dom, node),
                _ => None,
            };
        }
        false
    }
}

fn previous_sibling(dom: &dyn DomAccess, node: u32) -> Option<u32> {
    let parent = dom.parent_idx(node)?;
    let position = (0..dom.child_count(parent))
        .find(|&position| dom.child_at(parent, position) == Some(node))?;
    dom.child_at(parent, position.checked_sub(1)?)
}

impl Simple {
    fn matches(&self, dom: &dyn DomAccess, node: u32, scope: Option<u32>) -> bool {
        match self {
            Self::Type(name) => dom.tag(node) == name,
            Self::Universal | Self::AnyNamespace | Self::NoNamespace => true,
            Self::Id(name) => dom.id(node) == Some(name.as_str()),
            Self::Class(name) => dom.classes(node).contains(name),
            Self::Attribute {
                name, operation, ..
            } => dom
                .attribute(node, name)
                .is_some_and(|value| operation.matches(value)),
            Self::Root => dom.parent_idx(node).is_none(),
            Self::Scope => {
                scope.map_or_else(|| dom.parent_idx(node).is_none(), |scope| scope == node)
            }
            Self::Empty => !dom.has_content(node),
            Self::Not(selectors) => !selectors
                .iter()
                .any(|selector| selector.matches_compound(dom, node, 0, scope)),
            Self::Nth { kind, a, b, .. } => nth_matches(dom, node, *kind, *a, *b),
            Self::State(state) => match state {
                PseudoClass::Hover => dom.pseudo_state(node).contains(PseudoState::HOVER),
                PseudoClass::Active => dom.pseudo_state(node).contains(PseudoState::ACTIVE),
                PseudoClass::Focus => dom.pseudo_state(node).contains(PseudoState::FOCUS),
                PseudoClass::FocusVisible => {
                    dom.pseudo_state(node).contains(PseudoState::FOCUS_VISIBLE)
                }
                PseudoClass::FocusWithin => {
                    dom.pseudo_state(node).contains(PseudoState::FOCUS_WITHIN)
                }
                PseudoClass::FirstChild => nth_matches(dom, node, NthKind::Child, 0, 1),
                PseudoClass::LastChild => nth_matches(dom, node, NthKind::LastChild, 0, 1),
                PseudoClass::Checked => dom.is_checked(node),
                PseudoClass::Indeterminate => dom.is_indeterminate(node),
                PseudoClass::Disabled => dom.is_disabled(node),
                PseudoClass::Selected => dom.is_selected(node),
                PseudoClass::PlaceholderShown => dom.is_placeholder_shown(node),
                PseudoClass::State(state) => dom.has_custom_state(node, *state),
            },
        }
    }
}

fn nth_matches(dom: &dyn DomAccess, node: u32, kind: NthKind, a: i32, b: i32) -> bool {
    let mut position = 1_i64;
    let mut count = 1_i64;
    if let Some(parent) = dom.parent_idx(node) {
        count = 0;
        for index in 0..dom.child_count(parent) {
            let Some(child) = dom.child_at(parent, index) else {
                continue;
            };
            if matches!(
                kind,
                NthKind::OfType | NthKind::LastOfType | NthKind::OnlyOfType
            ) && dom.tag(child) != dom.tag(node)
            {
                continue;
            }
            count += 1;
            if child == node {
                position = count;
            }
        }
    }
    if matches!(kind, NthKind::OnlyChild | NthKind::OnlyOfType) {
        return count == 1;
    }
    if matches!(kind, NthKind::LastChild | NthKind::LastOfType) {
        position = count - position + 1;
    }
    let difference = position - i64::from(b);
    if a == 0 {
        difference == 0
    } else {
        difference % i64::from(a) == 0 && difference / i64::from(a) >= 0
    }
}

impl AttributeOperation {
    fn matches(&self, actual: &str) -> bool {
        let Self::Value {
            operator,
            value,
            case,
        } = self
        else {
            return true;
        };
        let equals = |left: &[u8], right: &[u8]| match case {
            AttributeCase::AsciiInsensitive => left.eq_ignore_ascii_case(right),
            _ => left == right,
        };
        let left = actual.as_bytes();
        let right = value.as_bytes();
        match operator {
            AttributeOperator::Equal => equals(left, right),
            AttributeOperator::Includes => {
                !value.is_empty()
                    && actual
                        .split([' ', '\t', '\n', '\r', '\u{c}'])
                        .any(|part| equals(part.as_bytes(), right))
            }
            AttributeOperator::DashMatch => {
                equals(left, right)
                    || (left.get(right.len()) == Some(&b'-') && equals(&left[..right.len()], right))
            }
            AttributeOperator::Prefix => {
                !right.is_empty()
                    && left
                        .get(..right.len())
                        .is_some_and(|prefix| equals(prefix, right))
            }
            AttributeOperator::Suffix => {
                !right.is_empty()
                    && left
                        .len()
                        .checked_sub(right.len())
                        .is_some_and(|start| equals(&left[start..], right))
            }
            AttributeOperator::Substring => {
                !right.is_empty() && left.windows(right.len()).any(|part| equals(part, right))
            }
        }
    }
}
