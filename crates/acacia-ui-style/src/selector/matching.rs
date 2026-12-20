use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

use cssparser::{Parser, ToCss};
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint, ParsedAttrSelectorOperation};
use selectors::bloom::BloomFilter;
use selectors::matching::{
    ElementSelectorFlags, MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches, SubjectOrPseudoElement, matches_complex_selector, matches_selector, matches_selector_list,
};
use selectors::parser::{Combinator, Component, ParseRelative, Selector};
use selectors::{Element, OpaqueElement, SelectorList};

use super::atoms::{AcaciaSelector, AtomIdent, AtomNs, AttrValue};
use super::canonical::CanonicalSelector;
use super::direction::{directionality, named_direction};
use super::language::{content_language, matches_language_range};
use super::{DomAccess, PseudoClass, PseudoElement, SelectorParser};
use crate::pseudo::PseudoState;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static MATCH_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Static address pool giving zero-allocation `OpaqueElement` identity for
/// node indices below `NODE_TOKENS.len()`, with a per-call heap fallback for
/// larger indices (keeps `#![forbid(unsafe_code)]`).
static NODE_TOKENS: [u8; 4096] = [0; 4096];
static PSEUDO_TOKEN: u8 = 0;

#[derive(Default)]
struct NodeTokens {
    overflow: RefCell<HashMap<u32, Box<u8>>>,
}

impl NodeTokens {
    fn opaque(&self, node: u32) -> OpaqueElement {
        if let Some(slot) = NODE_TOKENS.get(node as usize) {
            return OpaqueElement::new(slot);
        }
        let mut map = self.overflow.borrow_mut();
        let boxed = map.entry(node).or_insert_with(|| Box::new(0));
        OpaqueElement::new(boxed.as_ref())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ElementTarget {
    Element,
    Pseudo(PseudoElement, PseudoState),
    Picker(u32),
}

#[derive(Clone, Copy)]
struct DomElement<'a> {
    dom: &'a dyn DomAccess,
    node: u32,
    target: ElementTarget,
    tokens: &'a NodeTokens,
}

impl<'a> DomElement<'a> {
    fn element(dom: &'a dyn DomAccess, node: u32, tokens: &'a NodeTokens) -> Self {
        Self {
            dom,
            node,
            target: ElementTarget::Element,
            tokens,
        }
    }

    fn new(dom: &'a dyn DomAccess, node: u32, target: ElementTarget, tokens: &'a NodeTokens) -> Self {
        Self {
            dom,
            node,
            target,
            tokens,
        }
    }

    fn with_node(self, node: u32) -> Self {
        Self {
            dom: self.dom,
            node,
            target: ElementTarget::Element,
            tokens: self.tokens,
        }
    }
}

impl fmt::Debug for DomElement<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DomElement")
            .field("node", &self.node)
            .field("target", &self.target)
            .finish()
    }
}

impl Element for DomElement<'_> {
    type Impl = AcaciaSelector;

    fn opaque(&self) -> OpaqueElement {
        match self.target {
            ElementTarget::Element => self.tokens.opaque(self.node),
            ElementTarget::Picker(picker) => self.tokens.opaque(picker),
            ElementTarget::Pseudo(..) => OpaqueElement::new(&PSEUDO_TOKEN),
        }
    }

    fn parent_element(&self) -> Option<Self> {
        self.dom.parent_idx(self.node).map(|parent| self.with_node(parent))
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }

    fn pseudo_element_originating_element(&self) -> Option<Self> {
        self.is_pseudo_element().then(|| self.with_node(self.node))
    }

    fn is_pseudo_element(&self) -> bool {
        !matches!(self.target, ElementTarget::Element)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        let parent = self.dom.parent_idx(self.node)?;
        let count = self.dom.child_count(parent);
        let pos = (0..count).find(|&i| self.dom.child_at(parent, i) == Some(self.node))?;
        (0..pos)
            .rev()
            .find_map(|i| self.dom.child_at(parent, i))
            .map(|node| self.with_node(node))
    }

    fn next_sibling_element(&self) -> Option<Self> {
        let parent = self.dom.parent_idx(self.node)?;
        let count = self.dom.child_count(parent);
        let pos = (0..count).find(|&i| self.dom.child_at(parent, i) == Some(self.node))?;
        (pos + 1..count)
            .find_map(|i| self.dom.child_at(parent, i))
            .map(|node| self.with_node(node))
    }

    fn first_element_child(&self) -> Option<Self> {
        let count = self.dom.child_count(self.node);
        (0..count)
            .find_map(|i| self.dom.child_at(self.node, i))
            .map(|node| self.with_node(node))
    }

    fn is_html_element_in_html_document(&self) -> bool {
        false
    }

    fn has_local_name(&self, local_name: &str) -> bool {
        self.dom.tag(self.node).eq_ignore_ascii_case(local_name)
    }

    fn has_namespace(&self, ns: &str) -> bool {
        ns.is_empty()
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.dom.tag(self.node).eq_ignore_ascii_case(other.dom.tag(other.node))
    }

    fn attr_matches(
        &self,
        _ns: &NamespaceConstraint<&AtomNs>,
        local_name: &AtomIdent,
        operation: &AttrSelectorOperation<&AttrValue>,
    ) -> bool {
        let name = local_name.as_str();
        let actual = if name.bytes().any(|b| b.is_ascii_uppercase()) {
            self.dom.attribute(self.node, &name.to_ascii_lowercase())
        } else {
            self.dom.attribute(self.node, name)
        };
        actual.is_some_and(|value| operation.eval_str(value))
    }

    fn match_non_ts_pseudo_class(&self, pc: &PseudoClass, _context: &mut MatchingContext<Self::Impl>) -> bool {
        match self.target {
            ElementTarget::Element => match_pseudo_class(self.dom, self.node, pc),
            ElementTarget::Pseudo(_, part_state) => pc.interaction().is_some_and(|flag| part_state.contains(flag)),
            // CSS Pseudo-Elements 4 §5: tree-structural pseudo-classes never
            // match an element-backed pseudo-element.
            ElementTarget::Picker(picker) => match pc {
                PseudoClass::FirstChild | PseudoClass::LastChild => false,
                other => match_pseudo_class(self.dom, picker, other),
            },
        }
    }

    fn match_pseudo_element(&self, pe: &PseudoElement, _context: &mut MatchingContext<Self::Impl>) -> bool {
        match self.target {
            ElementTarget::Pseudo(slot, _) => slot == *pe,
            ElementTarget::Picker(_) => *pe == PseudoElement::Picker,
            ElementTarget::Element => false,
        }
    }

    fn apply_selector_flags(&self, _flags: ElementSelectorFlags) {}

    fn is_link(&self) -> bool {
        is_link_element(self.dom, self.node)
    }

    fn is_html_slot_element(&self) -> bool {
        false
    }

    fn has_id(&self, id: &AtomIdent, case_sensitivity: CaseSensitivity) -> bool {
        self.dom
            .id(self.node)
            .is_some_and(|actual| case_sensitivity.eq(actual.as_bytes(), id.as_str().as_bytes()))
    }

    fn has_class(&self, name: &AtomIdent, case_sensitivity: CaseSensitivity) -> bool {
        self.dom
            .classes(self.node)
            .iter()
            .any(|actual| case_sensitivity.eq(actual.as_bytes(), name.as_str().as_bytes()))
    }

    fn has_custom_state(&self, _name: &AtomIdent) -> bool {
        false
    }

    fn imported_part(&self, _name: &AtomIdent) -> Option<AtomIdent> {
        None
    }

    fn is_part(&self, _name: &AtomIdent) -> bool {
        false
    }

    fn is_empty(&self) -> bool {
        !self.dom.has_content(self.node)
    }

    fn is_root(&self) -> bool {
        self.dom.parent_idx(self.node).is_none()
    }

    fn ignores_nth_child_selectors(&self) -> bool {
        self.is_pseudo_element()
    }

    fn add_element_unique_hashes(&self, _filter: &mut BloomFilter) -> bool {
        false
    }
}

fn new_matching_context(caches: &mut SelectorCaches) -> MatchingContext<'_, AcaciaSelector> {
    MatchingContext::new(
        MatchingMode::Normal,
        None,
        caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    )
}

fn is_link_element(dom: &dyn DomAccess, node: u32) -> bool {
    let tag = dom.tag(node);
    (tag.eq_ignore_ascii_case("a") || tag.eq_ignore_ascii_case("area")) && dom.attribute(node, "href").is_some()
}

fn match_pseudo_class(dom: &dyn DomAccess, node: u32, state: &PseudoClass) -> bool {
    match state {
        PseudoClass::Hover => dom.pseudo_state(node).contains(PseudoState::HOVER),
        PseudoClass::Active => dom.pseudo_state(node).contains(PseudoState::ACTIVE),
        PseudoClass::Focus => dom.pseudo_state(node).contains(PseudoState::FOCUS),
        PseudoClass::FocusVisible => dom.pseudo_state(node).contains(PseudoState::FOCUS_VISIBLE),
        PseudoClass::FocusWithin => dom.pseudo_state(node).contains(PseudoState::FOCUS_WITHIN),
        PseudoClass::FirstChild => match dom.parent_idx(node) {
            None => true,
            Some(parent) => (0..dom.child_count(parent)).find_map(|i| dom.child_at(parent, i)) == Some(node),
        },
        PseudoClass::LastChild => match dom.parent_idx(node) {
            None => true,
            Some(parent) => (0..dom.child_count(parent)).rev().find_map(|i| dom.child_at(parent, i)) == Some(node),
        },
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
        PseudoClass::Link | PseudoClass::AnyLink => is_link_element(dom, node),
        PseudoClass::State(state) => dom.has_custom_state(node, *state),
        PseudoClass::Dir(direction) => {
            named_direction(direction).is_some_and(|named| named == directionality(dom, node))
        }
        PseudoClass::Lang(ranges) => {
            let language = content_language(dom, node);
            ranges.iter().any(|range| matches_language_range(language, range))
        }
    }
}

impl CanonicalSelector {
    pub fn matches(&self, dom: &dyn DomAccess, node: u32) -> bool {
        self.matches_pseudo(dom, node, None)
    }

    pub fn matches_in(&self, dom: &dyn DomAccess, node: u32, scope: u32) -> bool {
        if self.pseudo.is_some() {
            return false;
        }
        let tokens = NodeTokens::default();
        let mut caches = SelectorCaches::default();
        let mut context = new_matching_context(&mut caches);
        context.scope_element = Some(tokens.opaque(scope));
        let element = DomElement::element(dom, node, &tokens);
        matches_selector(&self.selector, 0, None, element, &mut context)
    }

    pub fn matches_pseudo(&self, dom: &dyn DomAccess, node: u32, pseudo: Option<(PseudoElement, PseudoState)>) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        MATCH_ATTEMPTS.with(|attempts| attempts.set(attempts.get() + 1));
        let target = match (self.pseudo, pseudo) {
            (None, None) => ElementTarget::Element,
            (Some(expected), Some((actual, part_state))) if expected == actual => {
                ElementTarget::Pseudo(actual, part_state)
            }
            _ => return false,
        };
        let tokens = NodeTokens::default();
        let mut caches = SelectorCaches::default();
        let mut context = new_matching_context(&mut caches);
        let element = DomElement::new(dom, node, target, &tokens);
        matches_selector(&self.selector, 0, None, element, &mut context)
    }

    /// Whether this `::picker(select)` selector styles `picker`: what precedes
    /// the pseudo-element is asked of `owner`, the select, and what follows it
    /// of the picker node itself.
    pub(crate) fn matches_picker(&self, dom: &dyn DomAccess, owner: u32, picker: u32) -> bool {
        if self.pseudo != Some(PseudoElement::Picker) {
            return false;
        }
        let tokens = NodeTokens::default();
        let mut caches = SelectorCaches::default();
        let mut context = new_matching_context(&mut caches);
        let element = DomElement::new(dom, owner, ElementTarget::Picker(picker), &tokens);
        matches_selector(&self.selector, 0, None, element, &mut context)
    }

    pub(crate) fn matches_owner(&self, dom: &dyn DomAccess, node: u32) -> bool {
        let mut iter = self.selector.iter();
        if self.pseudo.is_some() {
            let mut found = false;
            loop {
                for _ in &mut iter {}
                let Some(combinator) = iter.next_sequence() else {
                    break;
                };
                if combinator == Combinator::PseudoElement {
                    found = true;
                    break;
                }
            }
            if !found {
                return true;
            }
        }
        let tokens = NodeTokens::default();
        let mut caches = SelectorCaches::default();
        let mut context = new_matching_context(&mut caches);
        let element = DomElement::element(dom, node, &tokens);
        matches_complex_selector(iter, element, &mut context, SubjectOrPseudoElement::Yes).to_bool(true)
    }

    /// Selector match attempts on this thread since the previous call.
    #[cfg(any(test, feature = "test-support"))]
    pub fn take_match_attempts() -> usize {
        MATCH_ATTEMPTS.with(|attempts| attempts.replace(0))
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
        let tokens = NodeTokens::default();
        let mut caches = SelectorCaches::default();
        selector_state_reach(&self.selector, dom, node, changed, &tokens, &mut caches)
    }
}

fn selector_state_reach(
    selector: &Selector<AcaciaSelector>,
    dom: &dyn DomAccess,
    node: u32,
    changed: PseudoState,
    tokens: &NodeTokens,
    caches: &mut SelectorCaches,
) -> StateReach {
    let mut iter = selector.iter();
    if selector.has_pseudo_element() {
        let mut found = false;
        loop {
            for _ in &mut iter {}
            let Some(combinator) = iter.next_sequence() else {
                break;
            };
            if combinator == Combinator::PseudoElement {
                found = true;
                break;
            }
        }
        if !found {
            return StateReach::Nowhere;
        }
    }
    let mut reach = StateReach::Nowhere;
    let mut below = None;
    loop {
        let components: Vec<&Component<AcaciaSelector>> = iter.by_ref().collect();
        if !components.is_empty() {
            let found = compound_state_reach(&components, dom, node, changed, tokens, caches);
            if found != StateReach::Nowhere {
                let carried = match below {
                    None => found,
                    Some(Combinator::Child | Combinator::Descendant) => found.max(StateReach::Within),
                    Some(Combinator::NextSibling | Combinator::LaterSibling) => StateReach::Beside,
                    Some(_) => found,
                };
                reach = reach.max(carried);
            }
        }
        let Some(combinator) = iter.next_sequence() else {
            break;
        };
        below = Some(combinator);
    }
    reach
}

fn compound_state_reach(
    components: &[&Component<AcaciaSelector>],
    dom: &dyn DomAccess,
    node: u32,
    changed: PseudoState,
    tokens: &NodeTokens,
    caches: &mut SelectorCaches,
) -> StateReach {
    let mut reads = false;
    let mut holds = true;
    let mut nested = StateReach::Nowhere;
    let element = DomElement::element(dom, node, tokens);
    for &component in components {
        match component {
            Component::NonTSPseudoClass(class)
                if class.interaction().is_some_and(|state| changed.intersects(state)) =>
            {
                reads = true;
            }
            Component::Negation(list) | Component::Is(list) | Component::Where(list) => {
                let inner = list
                    .slice()
                    .iter()
                    .map(|s| selector_state_reach(s, dom, node, changed, tokens, caches))
                    .max()
                    .unwrap_or(StateReach::Nowhere);
                match inner {
                    StateReach::Nowhere => {
                        if holds {
                            let mut ctx = new_matching_context(caches);
                            let matched = matches_selector_list(list, element, &mut ctx);
                            holds &= if matches!(component, Component::Negation(_)) {
                                !matched
                            } else {
                                matched
                            };
                        }
                    }
                    // Asked of `node` itself, the nested selector reads the
                    // flip the way a state written beside it would.
                    StateReach::Itself => reads = true,
                    // Asked of another element, which the rest of this
                    // compound says nothing about.
                    _ => nested = nested.max(inner),
                }
            }
            Component::NthOf(nth_of) => {
                let inner = nth_of
                    .selectors()
                    .iter()
                    .map(|s| selector_state_reach(s, dom, node, changed, tokens, caches))
                    .max()
                    .unwrap_or(StateReach::Nowhere);
                if inner == StateReach::Nowhere {
                    if holds {
                        holds &= component_matches(component, element, caches);
                    }
                } else {
                    nested = nested.max(StateReach::Beside);
                }
            }
            other => {
                if holds {
                    holds &= component_matches(other, element, caches);
                }
            }
        }
    }
    let own = if reads && holds {
        StateReach::Itself
    } else {
        StateReach::Nowhere
    };
    own.max(nested)
}

fn component_matches(
    component: &Component<AcaciaSelector>,
    element: DomElement<'_>,
    caches: &mut SelectorCaches,
) -> bool {
    match component {
        Component::LocalName(name) => element.has_local_name(name.lower_name.as_str()),
        Component::ExplicitUniversalType | Component::ExplicitAnyNamespace | Component::ExplicitNoNamespace => true,
        Component::ID(id) => element.has_id(id, CaseSensitivity::CaseSensitive),
        Component::Class(class) => element.has_class(class, CaseSensitivity::CaseSensitive),
        Component::AttributeInNoNamespaceExists { local_name, .. } => element.has_attr_in_no_namespace(local_name),
        Component::AttributeInNoNamespace {
            local_name,
            operator,
            value,
            case_sensitivity,
        } => {
            let case = selectors::matching::to_unconditional_case_sensitivity(*case_sensitivity, element);
            element.attr_matches(
                &NamespaceConstraint::Any,
                local_name,
                &AttrSelectorOperation::WithValue {
                    operator: *operator,
                    case_sensitivity: case,
                    value,
                },
            )
        }
        Component::AttributeOther(attr) => {
            let op = match &attr.operation {
                ParsedAttrSelectorOperation::Exists => AttrSelectorOperation::Exists,
                ParsedAttrSelectorOperation::WithValue {
                    operator,
                    case_sensitivity,
                    value,
                } => AttrSelectorOperation::WithValue {
                    operator: *operator,
                    case_sensitivity: selectors::matching::to_unconditional_case_sensitivity(
                        *case_sensitivity,
                        element,
                    ),
                    value,
                },
            };
            element.attr_matches(&NamespaceConstraint::Any, &attr.local_name, &op)
        }
        Component::Root | Component::Scope | Component::ImplicitScope => element.is_root(),
        Component::Empty => element.is_empty(),
        Component::NonTSPseudoClass(state) => {
            let mut ctx = new_matching_context(caches);
            element.match_non_ts_pseudo_class(state, &mut ctx)
        }
        Component::Nth(_) | Component::NthOf(_) | Component::Has(_) => {
            let source = component.to_css_string();
            let mut parser = Parser::new(&source);
            let Ok(list) = SelectorList::parse(&SelectorParser, &mut parser, ParseRelative::No) else {
                return false;
            };
            let mut ctx = new_matching_context(caches);
            matches_selector_list(&list, element, &mut ctx)
        }
        Component::Invalid(_) => false,
        _ => false,
    }
}
