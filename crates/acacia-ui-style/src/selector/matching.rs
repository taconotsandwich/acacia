use super::canonical::*;
use super::direction::{directionality, named_direction};
use super::language::{content_language, matches_language_range};
use super::{DomAccess, PseudoClass, PseudoElement};
use crate::pseudo::PseudoState;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static MATCH_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl CanonicalSelector {
    pub fn matches(&self, dom: &dyn DomAccess, node: u32) -> bool {
        self.matches_pseudo(dom, node, None)
    }

    pub fn matches_in(&self, dom: &dyn DomAccess, node: u32, scope: u32) -> bool {
        self.pseudo.is_none() && self.matches_compound(dom, node, 0, Some(scope), None)
    }

    pub fn matches_pseudo(&self, dom: &dyn DomAccess, node: u32, pseudo: Option<(PseudoElement, PseudoState)>) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        MATCH_ATTEMPTS.with(|attempts| attempts.set(attempts.get() + 1));
        match (self.pseudo, pseudo) {
            (None, None) => self.matches_compound(dom, node, 0, None, None),
            (Some(expected), Some((actual, part_state))) if expected == actual => {
                self.pseudo_states
                    .iter()
                    .all(|state| state.matches_part(dom, part_state, None))
                    && self.matches_compound(dom, node, 0, None, None)
            }
            _ => false,
        }
    }

    /// Whether this `::picker(select)` selector styles `picker`: what precedes
    /// the pseudo-element is asked of `owner`, the select, and what follows it
    /// of the picker node itself.
    pub(crate) fn matches_picker(&self, dom: &dyn DomAccess, owner: u32, picker: u32) -> bool {
        self.pseudo == Some(PseudoElement::Picker)
            && self.matches_owner(dom, owner)
            && self
                .pseudo_states
                .iter()
                .all(|state| state.matches_part(dom, PseudoState::empty(), Some(picker)))
    }

    pub(crate) fn matches_owner(&self, dom: &dyn DomAccess, node: u32) -> bool {
        self.matches_compound(dom, node, 0, None, None)
    }

    /// Selector match attempts on this thread since the previous call.
    #[cfg(any(test, feature = "test-support"))]
    pub fn take_match_attempts() -> usize {
        MATCH_ATTEMPTS.with(|attempts| attempts.replace(0))
    }

    fn matches_compound(
        &self,
        dom: &dyn DomAccess,
        node: u32,
        index: usize,
        scope: Option<u32>,
        anchor: Option<u32>,
    ) -> bool {
        let compound = &self.compounds[index];
        if !compound
            .simple
            .iter()
            .all(|simple| simple.matches(dom, node, scope, anchor))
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
            if self.matches_compound(dom, node, index + 1, scope, anchor) {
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

/// How far flipping interaction states on one element carries into what the
/// selectors match, from the narrowest reach to the widest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StateReach {
    /// No element's answer changes.
    Nowhere,
    /// Only the element's own answer changes. What it inherits down changes
    /// with it, so the elements inside it are still read again.
    Itself,
    /// The answers of the element and of elements inside it change.
    Within,
    /// Those, and the answers of the siblings after it and of everything
    /// inside them: a sibling combinator carries a state sideways.
    Beside,
}

impl CanonicalSelector {
    /// How far flipping the interaction states in `changed` on `node` can
    /// move this selector's answer, for whichever element it is asked about.
    ///
    /// Only a compound that reads a flipped state, and whose other conditions
    /// hold on `node`, can start or stop matching there. A combinator climbs
    /// to a parent or steps back to an earlier sibling, so the element asked
    /// about sits inside `node`, or inside a sibling after it when the
    /// combinator next to `node`'s compound is a sibling one.
    pub(crate) fn state_reach(&self, dom: &dyn DomAccess, node: u32, changed: PseudoState) -> StateReach {
        let mut reach = StateReach::Nowhere;
        for (index, compound) in self.compounds.iter().enumerate() {
            let found = compound.state_reach(dom, node, changed);
            if found == StateReach::Nowhere {
                continue;
            }
            let below = index.checked_sub(1).and_then(|below| self.compounds[below].relation);
            let carried = match below {
                None => found,
                Some(Relation::Child | Relation::Descendant) => found.max(StateReach::Within),
                Some(Relation::NextSibling | Relation::LaterSibling) => StateReach::Beside,
            };
            reach = reach.max(carried);
        }
        reach
    }
}

impl Compound {
    /// Where the element this compound is asked about sits, when flipping the
    /// states in `changed` on `node` can change its answer.
    fn state_reach(&self, dom: &dyn DomAccess, node: u32, changed: PseudoState) -> StateReach {
        let mut reads = false;
        let mut holds = true;
        let mut nested = StateReach::Nowhere;
        for simple in &self.simple {
            match simple {
                Simple::State(class) if class.interaction().is_some_and(|state| changed.intersects(state)) => {
                    reads = true;
                }
                Simple::Not(selectors) | Simple::Is(selectors) | Simple::Where(selectors) => {
                    let inner = selectors
                        .iter()
                        .map(|selector| selector.state_reach(dom, node, changed))
                        .max()
                        .unwrap_or(StateReach::Nowhere);
                    match inner {
                        StateReach::Nowhere => holds &= simple.matches(dom, node, None, None),
                        // Asked of `node` itself, the nested selector reads the flip
                        // the way a state written beside it would.
                        StateReach::Itself => reads = true,
                        // Asked of another element, which the rest of this
                        // compound says nothing about.
                        _ => nested = nested.max(inner),
                    }
                }
                Simple::NthOf { of, .. } => {
                    let inner = of
                        .iter()
                        .map(|selector| selector.state_reach(dom, node, changed))
                        .max()
                        .unwrap_or(StateReach::Nowhere);
                    if inner == StateReach::Nowhere {
                        holds &= simple.matches(dom, node, None, None);
                    } else {
                        nested = nested.max(StateReach::Beside);
                    }
                }
                _ => holds &= simple.matches(dom, node, None, None),
            }
        }
        let own = if reads && holds {
            StateReach::Itself
        } else {
            StateReach::Nowhere
        };
        own.max(nested)
    }
}

fn previous_sibling(dom: &dyn DomAccess, node: u32) -> Option<u32> {
    let parent = dom.parent_idx(node)?;
    let position = (0..dom.child_count(parent)).find(|&position| dom.child_at(parent, position) == Some(node))?;
    dom.child_at(parent, position.checked_sub(1)?)
}

fn next_sibling(dom: &dyn DomAccess, node: u32) -> Option<u32> {
    let parent = dom.parent_idx(node)?;
    let position = (0..dom.child_count(parent)).find(|&position| dom.child_at(parent, position) == Some(node))?;
    dom.child_at(parent, position + 1)
}

fn any_descendant(dom: &dyn DomAccess, root: u32, predicate: &mut impl FnMut(u32) -> bool) -> bool {
    let mut stack = Vec::new();
    let count = dom.child_count(root);
    for idx in (0..count).rev() {
        if let Some(child) = dom.child_at(root, idx) {
            stack.push(child);
        }
    }
    while let Some(node) = stack.pop() {
        if predicate(node) {
            return true;
        }
        let child_count = dom.child_count(node);
        for idx in (0..child_count).rev() {
            if let Some(child) = dom.child_at(node, idx) {
                stack.push(child);
            }
        }
    }
    false
}

fn relative_has_matches(dom: &dyn DomAccess, anchor: u32, rel: &RelativeHas, scope: Option<u32>) -> bool {
    let mut check = |candidate| rel.selector.matches_compound(dom, candidate, 0, scope, Some(anchor));
    match rel.hint {
        HasHint::Child => (0..dom.child_count(anchor)).any(|i| dom.child_at(anchor, i).is_some_and(check)),
        HasHint::Subtree => any_descendant(dom, anchor, &mut check),
        HasHint::NextSibling => next_sibling(dom, anchor).is_some_and(check),
        HasHint::NextSiblingSubtree => {
            next_sibling(dom, anchor).is_some_and(|sib| check(sib) || any_descendant(dom, sib, &mut check))
        }
        HasHint::Sibling => {
            let mut sib = next_sibling(dom, anchor);
            while let Some(node) = sib {
                if check(node) {
                    return true;
                }
                sib = next_sibling(dom, node);
            }
            false
        }
        HasHint::SiblingSubtree => {
            let mut sib = next_sibling(dom, anchor);
            while let Some(node) = sib {
                if check(node) || any_descendant(dom, node, &mut check) {
                    return true;
                }
                sib = next_sibling(dom, node);
            }
            false
        }
    }
}

impl Simple {
    /// Whether a condition written after a pseudo-element holds: against the
    /// part's own interaction state, or against `picker`, the node that backs
    /// `::picker(select)`. CSS Pseudo-Elements 4 §5: tree-structural
    /// pseudo-classes never match an element-backed pseudo-element.
    fn matches_part(&self, dom: &dyn DomAccess, part_state: PseudoState, picker: Option<u32>) -> bool {
        let matches = |selector: &CanonicalSelector| {
            selector.compounds[0]
                .simple
                .iter()
                .all(|state| state.matches_part(dom, part_state, picker))
        };
        match self {
            Self::Not(nested) => !nested.iter().any(matches),
            Self::Is(nested) | Self::Where(nested) => nested.iter().any(matches),
            Self::State(PseudoClass::FirstChild | PseudoClass::LastChild) => false,
            Self::State(state) => picker.map_or_else(
                || state.interaction().is_some_and(|flag| part_state.contains(flag)),
                |picker| self.matches(dom, picker, None, None),
            ),
            _ => false,
        }
    }

    fn matches(&self, dom: &dyn DomAccess, node: u32, scope: Option<u32>, anchor: Option<u32>) -> bool {
        match self {
            Self::Type(name) => dom.tag(node).eq_ignore_ascii_case(name),
            Self::Universal | Self::AnyNamespace | Self::NoNamespace => true,
            Self::Id(name) => dom.id(node) == Some(name.as_str()),
            Self::Class(name) => dom.classes(node).contains(name),
            Self::Attribute { name, operation, .. } => {
                dom.attribute(node, name).is_some_and(|value| operation.matches(value))
            }
            Self::Root => dom.parent_idx(node).is_none(),
            Self::Scope => scope.map_or_else(|| dom.parent_idx(node).is_none(), |scope| scope == node),
            Self::Empty => !dom.has_content(node),
            Self::Not(selectors) => !selectors
                .iter()
                .any(|selector| selector.matches_compound(dom, node, 0, scope, anchor)),
            Self::Is(selectors) | Self::Where(selectors) => selectors
                .iter()
                .any(|selector| selector.matches_compound(dom, node, 0, scope, anchor)),
            Self::Has(rels) => rels.iter().any(|rel| relative_has_matches(dom, node, rel, scope)),
            Self::Nth { kind, a, b, .. } => nth_matches(dom, node, *kind, *a, *b),
            Self::NthOf { kind, a, b, of } => {
                let matches_list = |candidate: u32| {
                    of.iter()
                        .any(|selector| selector.matches_compound(dom, candidate, 0, scope, anchor))
                };
                if !matches_list(node) {
                    return false;
                }
                nth_matches_with(dom, node, *kind, *a, *b, matches_list)
            }
            Self::RelativeAnchor => anchor == Some(node),
            Self::Invalid(_) => false,
            Self::State(state) => match state {
                PseudoClass::Hover => dom.pseudo_state(node).contains(PseudoState::HOVER),
                PseudoClass::Active => dom.pseudo_state(node).contains(PseudoState::ACTIVE),
                PseudoClass::Focus => dom.pseudo_state(node).contains(PseudoState::FOCUS),
                PseudoClass::FocusVisible => dom.pseudo_state(node).contains(PseudoState::FOCUS_VISIBLE),
                PseudoClass::FocusWithin => dom.pseudo_state(node).contains(PseudoState::FOCUS_WITHIN),
                PseudoClass::FirstChild => nth_matches(dom, node, NthKind::Child, 0, 1),
                PseudoClass::LastChild => nth_matches(dom, node, NthKind::LastChild, 0, 1),
                PseudoClass::Checked => dom.is_checked(node),
                PseudoClass::Indeterminate => dom.is_indeterminate(node),
                PseudoClass::Disabled => dom.is_disabled(node),
                PseudoClass::Enabled => dom.is_enabled(node),
                PseudoClass::ReadOnly => dom.is_read_only(node),
                PseudoClass::ReadWrite => dom.is_read_write(node),
                PseudoClass::InRange => dom.is_in_range(node),
                PseudoClass::OutOfRange => dom.is_out_of_range(node),
                PseudoClass::Default => dom.is_default(node),
                PseudoClass::Open => dom.is_open(node),
                PseudoClass::PopoverOpen => dom.is_popover_open(node),
                PseudoClass::Modal => dom.is_modal(node),
                PseudoClass::PlaceholderShown => dom.is_placeholder_shown(node),
                // HTML §4.16.2: `a` and `area` elements with an `href`.
                PseudoClass::Link | PseudoClass::AnyLink => {
                    let tag = dom.tag(node);
                    (tag.eq_ignore_ascii_case("a") || tag.eq_ignore_ascii_case("area"))
                        && dom.attribute(node, "href").is_some()
                }
                PseudoClass::State(state) => dom.has_custom_state(node, *state),
                PseudoClass::Dir(direction) => {
                    named_direction(direction).is_some_and(|named| named == directionality(dom, node))
                }
                PseudoClass::Lang(ranges) => {
                    let language = content_language(dom, node);
                    ranges.iter().any(|range| matches_language_range(language, range))
                }
            },
        }
    }
}

fn nth_matches(dom: &dyn DomAccess, node: u32, kind: NthKind, a: i32, b: i32) -> bool {
    let type_filtered = matches!(kind, NthKind::OfType | NthKind::LastOfType | NthKind::OnlyOfType);
    nth_matches_with(dom, node, kind, a, b, |child| {
        !type_filtered || dom.tag(child).eq_ignore_ascii_case(dom.tag(node))
    })
}

fn nth_matches_with(
    dom: &dyn DomAccess,
    node: u32,
    kind: NthKind,
    a: i32,
    b: i32,
    include: impl Fn(u32) -> bool,
) -> bool {
    let mut position = 1_i64;
    let mut count = 1_i64;
    if let Some(parent) = dom.parent_idx(node) {
        count = 0;
        for index in 0..dom.child_count(parent) {
            let Some(child) = dom.child_at(parent, index) else {
                continue;
            };
            if !include(child) {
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
        let Self::Value { operator, value, case } = self else {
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
                equals(left, right) || (left.get(right.len()) == Some(&b'-') && equals(&left[..right.len()], right))
            }
            AttributeOperator::Prefix => {
                !right.is_empty() && left.get(..right.len()).is_some_and(|prefix| equals(prefix, right))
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
