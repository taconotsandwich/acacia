use std::fmt;

use acacia_ui_api::UIStateId;
use cssparser::{Parser, ToCss};
use selectors::SelectorList;
use selectors::attr::NamespaceConstraint;
use selectors::parser::{Combinator, Component, ParseRelative, RelativeSelector, Selector};
use selectors::visitor::{SelectorListKind, SelectorVisitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::atoms::AcaciaSelector;
use super::{AtomIdent, PseudoClass, PseudoElement, SelectorParser};

/// Counts of ID, class, and type selectors in cascade order.
pub type Specificity = [usize; 3];

const MAX_10BIT: u32 = (1 << 10) - 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalSelector {
    pub(super) selector: Selector<AcaciaSelector>,
    pub(super) pseudo: Option<PseudoElement>,
    specificity: Specificity,
}

pub(crate) enum SelectorKey<'a> {
    Id(&'a str),
    Class(&'a str),
    Tag(&'a str),
}

pub(crate) fn parse_selectors<'i>(input: &mut Parser<'i>) -> Result<Vec<CanonicalSelector>, ()> {
    let parsed = SelectorList::parse(&SelectorParser, input, ParseRelative::No).map_err(|_| ())?;
    Ok(parsed
        .slice()
        .iter()
        .cloned()
        .map(CanonicalSelector::from_selector)
        .collect())
}

impl CanonicalSelector {
    pub(super) fn from_selector(selector: Selector<AcaciaSelector>) -> Self {
        let pseudo = selector.pseudo_element().copied();
        let specificity = specificity_of(&selector);
        Self {
            selector,
            pseudo,
            specificity,
        }
    }

    pub fn specificity(&self) -> Specificity {
        self.specificity
    }

    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        self.pseudo
    }

    pub(crate) fn reads_structure(&self) -> bool {
        let mut visitor = StructureVisitor { found: false };
        self.selector.visit(&mut visitor);
        visitor.found
    }

    /// Whether this selector reads any element's `style` attribute, including
    /// inside functional pseudo-classes.
    pub fn reads_style_attribute(&self) -> bool {
        let mut reads = false;
        self.visit_attribute_reads(&mut |name| reads |= name == "style");
        reads
    }

    pub(crate) fn visit_attribute_reads(&self, visit: &mut impl FnMut(&str)) {
        let mut visitor = AttributeVisitor { visit };
        self.selector.visit(&mut visitor);
    }

    /// One necessary condition on the element itself, never on an ancestor
    /// or inside a negation. A selector without one stays in the unkeyed set.
    pub(crate) fn key(&self) -> Option<SelectorKey<'_>> {
        let mut iter = self.selector.iter_raw_match_order();
        if self.pseudo.is_some()
            && !iter.any(|component| matches!(component, Component::Combinator(Combinator::PseudoElement)))
        {
            return None;
        }
        let mut class = None;
        let mut tag = None;
        for component in iter {
            match component {
                Component::Combinator(_) => break,
                Component::ID(id) => return Some(SelectorKey::Id(id.as_str())),
                Component::Class(value) if class.is_none() => class = Some(value.as_str()),
                Component::LocalName(name) if tag.is_none() => tag = Some(name.lower_name.as_str()),
                _ => {}
            }
        }
        class.map(SelectorKey::Class).or_else(|| tag.map(SelectorKey::Tag))
    }

    /// The class this selector names when it names nothing else: one compound
    /// holding one class and no pseudo-element, as `.keyword` is.
    pub(crate) fn bare_class(&self) -> Option<&str> {
        if self.pseudo.is_some() {
            return None;
        }
        let mut iter = self.selector.iter_raw_match_order();
        match (iter.next(), iter.next()) {
            (Some(Component::Class(class)), None) => Some(class.as_str()),
            _ => None,
        }
    }

    pub(crate) fn collect_custom_states(&self, states: &mut Vec<UIStateId>) {
        let mut visitor = CustomStateVisitor { states };
        self.selector.visit(&mut visitor);
    }
}

impl fmt::Display for CanonicalSelector {
    fn fmt(&self, dest: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.selector.to_css(dest)
    }
}

impl ToCss for CanonicalSelector {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        self.selector.to_css(dest)
    }
}

impl Serialize for CanonicalSelector {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.selector.to_css_string())
    }
}

impl<'de> Deserialize<'de> for CanonicalSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let source = String::deserialize(deserializer)?;
        let mut selectors = super::parse_selector_list(&source).map_err(serde::de::Error::custom)?;
        if selectors.len() != 1 {
            return Err(serde::de::Error::custom(format!(
                "expected one selector in `{source}`, found {}",
                selectors.len()
            )));
        }
        Ok(selectors.remove(0))
    }
}

/// Unpack `selectors`'s 10-bit-packed specificity, falling back to an exact
/// count when any bucket saturates at 1023 so counts above 1023 still compare
/// lexicographically without clamping.
fn specificity_of(selector: &Selector<AcaciaSelector>) -> Specificity {
    let packed = selector.specificity();
    let ids = packed >> 20;
    let classes = (packed >> 10) & MAX_10BIT;
    let types = packed & MAX_10BIT;
    if ids < MAX_10BIT && classes < MAX_10BIT && types < MAX_10BIT {
        return [ids as usize, classes as usize, types as usize];
    }
    exact_specificity(selector)
}

fn exact_specificity(selector: &Selector<AcaciaSelector>) -> Specificity {
    let mut total = [0usize; 3];
    for component in selector.iter_raw_match_order() {
        let add = match component {
            Component::ID(_) => [1, 0, 0],
            Component::LocalName(_) | Component::PseudoElement(_) => [0, 0, 1],
            Component::Class(_)
            | Component::AttributeInNoNamespace { .. }
            | Component::AttributeInNoNamespaceExists { .. }
            | Component::AttributeOther(_)
            | Component::Root
            | Component::Empty
            | Component::Scope
            | Component::Nth(_)
            | Component::NonTSPseudoClass(_) => [0, 1, 0],
            Component::Negation(list) | Component::Is(list) => {
                list.slice().iter().map(exact_specificity).max().unwrap_or([0; 3])
            }
            Component::Where(_) => [0; 3],
            Component::Has(rels) => rels
                .iter()
                .map(|rel| exact_specificity(&rel.selector))
                .max()
                .unwrap_or([0; 3]),
            Component::NthOf(nth_of) => {
                let [a, b, c] = nth_of.selectors().iter().map(exact_specificity).max().unwrap_or([0; 3]);
                [a, b + 1, c]
            }
            _ => [0; 3],
        };
        total[0] += add[0];
        total[1] += add[1];
        total[2] += add[2];
    }
    total
}

struct StructureVisitor {
    found: bool,
}

impl SelectorVisitor for StructureVisitor {
    type Impl = AcaciaSelector;

    fn visit_complex_selector(&mut self, combinator_to_right: Option<Combinator>) -> bool {
        if matches!(
            combinator_to_right,
            Some(Combinator::NextSibling | Combinator::LaterSibling)
        ) {
            self.found = true;
            return false;
        }
        true
    }

    fn visit_simple_selector(&mut self, component: &Component<AcaciaSelector>) -> bool {
        if matches!(
            component,
            Component::Root
                | Component::Scope
                | Component::ImplicitScope
                | Component::Empty
                | Component::Nth(_)
                | Component::NthOf(_)
                | Component::Has(_)
                | Component::NonTSPseudoClass(PseudoClass::FirstChild | PseudoClass::LastChild)
        ) {
            self.found = true;
            return false;
        }
        true
    }

    fn visit_selector_list(&mut self, list_kind: SelectorListKind, list: &[Selector<AcaciaSelector>]) -> bool {
        if !list_kind.intersects(SelectorListKind::NEGATION | SelectorListKind::IS | SelectorListKind::WHERE) {
            return true;
        }
        for nested in list {
            if !nested.visit(self) {
                return false;
            }
        }
        true
    }
}

struct AttributeVisitor<'a, F> {
    visit: &'a mut F,
}

impl<F: FnMut(&str)> SelectorVisitor for AttributeVisitor<'_, F> {
    type Impl = AcaciaSelector;

    fn visit_attribute_selector(
        &mut self,
        _namespace: &NamespaceConstraint<&super::AtomNs>,
        local_name: &AtomIdent,
        _local_name_lower: &AtomIdent,
    ) -> bool {
        let name = local_name.as_str();
        if name.bytes().any(|b| b.is_ascii_uppercase()) {
            (self.visit)(&name.to_ascii_lowercase());
        } else {
            (self.visit)(name);
        }
        true
    }

    fn visit_simple_selector(&mut self, component: &Component<AcaciaSelector>) -> bool {
        if let Component::NonTSPseudoClass(state) = component {
            for name in state.attribute_inputs() {
                (self.visit)(name);
            }
        }
        true
    }

    fn visit_relative_selector_list(&mut self, list: &[RelativeSelector<AcaciaSelector>]) -> bool {
        for rel in list {
            rel.selector.visit(self);
        }
        true
    }
}

struct CustomStateVisitor<'a> {
    states: &'a mut Vec<UIStateId>,
}

impl SelectorVisitor for CustomStateVisitor<'_> {
    type Impl = AcaciaSelector;

    fn visit_simple_selector(&mut self, component: &Component<AcaciaSelector>) -> bool {
        if let Component::NonTSPseudoClass(PseudoClass::State(state)) = component
            && !self.states.contains(state)
        {
            self.states.push(*state);
        }
        true
    }

    fn visit_relative_selector_list(&mut self, list: &[RelativeSelector<AcaciaSelector>]) -> bool {
        for rel in list {
            rel.selector.visit(self);
        }
        true
    }
}
