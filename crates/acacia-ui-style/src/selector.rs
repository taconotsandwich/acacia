use std::fmt;

use acacia_ui_api::UiStateId;
use cssparser::{Parser, ParserInput, ToCss};
use precomputed_hash::PrecomputedHash;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};
use selectors::matching::{matches_selector, ElementSelectorFlags};
use selectors::parser::{self, NonTSPseudoClass, ParseRelative, SelectorImpl};
use selectors::Element;
use selectors::SelectorList;

use crate::custom_state::{custom_state_name, intern_custom_state};
use crate::pseudo::PseudoState;
use crate::specified::Declaration;

/// Trait providing read-only DOM tree access for CSS selector matching.
///
/// Implementations supply per-node metadata (tag, id, classes, pseudo state)
/// and structural information (parent, children) so that the `selectors` crate
/// can evaluate descendant, child, and sibling combinators.
pub trait DomAccess {
    fn tag(&self, idx: u32) -> &str;
    fn id(&self, idx: u32) -> Option<&str>;
    fn classes(&self, idx: u32) -> &[String];
    fn pseudo_state(&self, idx: u32) -> PseudoState;
    fn parent_idx(&self, idx: u32) -> Option<u32>;
    /// Number of element children. Text nodes are deliberately excluded from
    /// selector sibling and structural-pseudo calculations.
    fn child_count(&self, idx: u32) -> usize;
    /// Element child at `position`, excluding intervening text nodes.
    fn child_at(&self, idx: u32, position: usize) -> Option<u32>;

    /// Whether the node has any element or text content. This is distinct from
    /// `child_count` because CSS `:empty` treats text as content even though
    /// text does not participate in element sibling selectors.
    fn has_content(&self, idx: u32) -> bool {
        self.child_count(idx) != 0
    }

    fn attribute(&self, _idx: u32, _name: &str) -> Option<&str> {
        None
    }

    /// The element's `style` attribute, already parsed. A compiled document
    /// carries declarations, never the authored text, so nothing downstream of
    /// the compiler parses an inline style again.
    fn inline_declarations(&self, _idx: u32) -> &[Declaration] {
        &[]
    }

    /// The element's runtime style overrides, already parsed. A presentation
    /// mutation is written once and read on every resolve, so it reaches the
    /// cascade as the declarations it wrote rather than as text to parse again.
    fn presentation_declarations(&self, _idx: u32) -> &[Declaration] {
        &[]
    }

    /// Whether the node's runtime control state is checked, surfacing the
    /// `DomNode::is_checked` accessor to the `:checked` selector. Defaults to
    /// `false` for nodes that carry no checkable control state.
    fn is_checked(&self, _idx: u32) -> bool {
        false
    }

    /// Whether the node's control is disabled, surfacing `DomNode::is_disabled`
    /// to the `:disabled` selector. Defaults to `false`.
    fn is_disabled(&self, _idx: u32) -> bool {
        false
    }

    /// Whether one custom presentation state is set on the node, answering the
    /// `:state()` selector. The state is the identifier
    /// [`crate::custom_state::intern_custom_state`] handed out for the name the
    /// author wrote, which is the same identifier the surface that set the
    /// state was given. Defaults to `false` for a tree that carries no
    /// runtime state.
    fn has_custom_state(&self, _idx: u32, _state: UiStateId) -> bool {
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcaciaSelector;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct AtomIdent(String);

impl AtomIdent {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for AtomIdent {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl std::borrow::Borrow<str> for AtomIdent {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl ToCss for AtomIdent {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        cssparser::serialize_identifier(&self.0, dest)
    }
}

impl PrecomputedHash for AtomIdent {
    fn precomputed_hash(&self) -> u32 {
        let mut h: u32 = 5381;
        for b in self.0.bytes() {
            h = h.wrapping_mul(33).wrapping_add(u32::from(b));
        }
        h
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct AtomNs(String);

impl From<&str> for AtomNs {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl std::borrow::Borrow<str> for AtomNs {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl ToCss for AtomNs {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        dest.write_str(&self.0)
    }
}

impl PrecomputedHash for AtomNs {
    fn precomputed_hash(&self) -> u32 {
        let mut h: u32 = 5381;
        for b in self.0.bytes() {
            h = h.wrapping_mul(33).wrapping_add(u32::from(b));
        }
        h
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AttrValue(String);

impl From<&str> for AttrValue {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl ToCss for AttrValue {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        cssparser::serialize_string(&self.0, dest)
    }
}

impl AsRef<str> for AttrValue {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PseudoClass {
    Hover,
    Active,
    Focus,
    FirstChild,
    LastChild,
    Checked,
    Disabled,
    /// `:state(name)`, carrying the identifier the name was interned under
    /// rather than the name itself, so matching compares two numbers and the
    /// state a runtime surface set is the state the selector asks about.
    State(UiStateId),
}

impl ToCss for PseudoClass {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        match self {
            PseudoClass::Hover => dest.write_str(":hover"),
            PseudoClass::Active => dest.write_str(":active"),
            PseudoClass::Focus => dest.write_str(":focus"),
            PseudoClass::FirstChild => dest.write_str(":first-child"),
            PseudoClass::LastChild => dest.write_str(":last-child"),
            PseudoClass::Checked => dest.write_str(":checked"),
            PseudoClass::Disabled => dest.write_str(":disabled"),
            PseudoClass::State(state) => {
                // The identifier came from interning the name, so the store
                // still holds it and the canonical text an author reads back
                // is the name they wrote.
                let name = custom_state_name(*state).unwrap_or_default();
                dest.write_str(":state(")?;
                cssparser::serialize_identifier(&name, dest)?;
                dest.write_str(")")
            }
        }
    }
}

impl NonTSPseudoClass for PseudoClass {
    type Impl = AcaciaSelector;

    fn is_active_or_hover(&self) -> bool {
        matches!(self, PseudoClass::Hover | PseudoClass::Active)
    }

    fn is_user_action_state(&self) -> bool {
        matches!(
            self,
            PseudoClass::Hover | PseudoClass::Active | PseudoClass::Focus
        )
    }
}

/// A box a rule asks the runtime to derive for an element, rather than a node
/// the document holds.
///
/// The two are the ends of the element's own box: `::before` is the first box
/// inside it and `::after` the last. Nothing authors one -- no selector parses
/// a pseudo element yet -- but the runtime already owns what a derived box is,
/// where it sits and when it paints, and this names the two of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PseudoElement {
    /// The derived box before the element's own content.
    Before,
    /// The derived box after it.
    After,
}

impl PseudoElement {
    /// Both pseudo elements, in the order their boxes paint.
    pub const ALL: [PseudoElement; 2] = [PseudoElement::Before, PseudoElement::After];

    /// The name an author writes for this box.
    pub fn css_name(self) -> &'static str {
        match self {
            PseudoElement::Before => "::before",
            PseudoElement::After => "::after",
        }
    }
}

impl ToCss for PseudoElement {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        dest.write_str(self.css_name())
    }
}

impl parser::PseudoElement for PseudoElement {
    type Impl = AcaciaSelector;
}

impl SelectorImpl for AcaciaSelector {
    type ExtraMatchingData<'a> = ();
    type AttrValue = AttrValue;
    type Identifier = AtomIdent;
    type LocalName = AtomIdent;
    type NamespaceUrl = AtomNs;
    type NamespacePrefix = AtomNs;
    type BorrowedLocalName = str;
    type BorrowedNamespaceUrl = str;
    type NonTSPseudoClass = PseudoClass;
    type PseudoElement = PseudoElement;
}

pub struct SelectorParser;

impl<'i> parser::Parser<'i> for SelectorParser {
    type Impl = AcaciaSelector;
    type Error = selectors::parser::SelectorParseErrorKind<'i>;

    fn parse_non_ts_pseudo_class(
        &self,
        _location: cssparser::SourceLocation,
        name: cssparser::CowRcStr<'i>,
    ) -> Result<PseudoClass, cssparser::ParseError<'i, Self::Error>> {
        match name.as_ref() {
            "hover" => Ok(PseudoClass::Hover),
            "active" => Ok(PseudoClass::Active),
            "focus" => Ok(PseudoClass::Focus),
            "first-child" => Ok(PseudoClass::FirstChild),
            "last-child" => Ok(PseudoClass::LastChild),
            "checked" => Ok(PseudoClass::Checked),
            "disabled" => Ok(PseudoClass::Disabled),
            _ => Err(cssparser::ParseError {
                kind: cssparser::ParseErrorKind::Custom(
                    selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement(
                        name,
                    ),
                ),
                location: _location,
            }),
        }
    }

    /// `:state(name)` is the one functional pseudo-class this engine has.
    ///
    /// The name is interned as it is parsed, so the rule carries the same
    /// identifier the presentation surface is given for that name and matching
    /// never compares strings. A `:state()` with anything but one identifier
    /// inside it is refused, and the rule carrying it is dropped with the
    /// diagnostic every unsupported selector gets.
    fn parse_non_ts_functional_pseudo_class<'t>(
        &self,
        name: cssparser::CowRcStr<'i>,
        parser: &mut Parser<'i, 't>,
        _after_part: bool,
    ) -> Result<PseudoClass, cssparser::ParseError<'i, Self::Error>> {
        if name.as_ref() != "state" {
            return Err(parser.new_custom_error(
                selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement(name),
            ));
        }
        let state = parser.expect_ident()?.as_ref().to_owned();
        Ok(PseudoClass::State(intern_custom_state(&state)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectorMatch {
    pub specificity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unsupported selector `{selector}`")]
pub struct SelectorMatchError {
    selector: String,
}

/// Parse and match one authored selector list with the same parser and matcher
/// used by the runtime cascade. When more than one selector in the list
/// matches, the highest matching specificity is returned, matching cascade
/// behavior.
pub fn match_selector_text(
    dom: &dyn DomAccess,
    node_index: u32,
    selector_text: &str,
) -> Result<Option<SelectorMatch>, SelectorMatchError> {
    let mut input = ParserInput::new(selector_text);
    let mut parser = Parser::new(&mut input);
    let selectors =
        SelectorList::parse(&SelectorParser, &mut parser, ParseRelative::No).map_err(|_| {
            SelectorMatchError {
                selector: selector_text.to_owned(),
            }
        })?;
    parser.expect_exhausted().map_err(|_| SelectorMatchError {
        selector: selector_text.to_owned(),
    })?;

    let element = UiElement {
        dom,
        index: node_index,
    };
    let mut caches = SelectorCaches::default();
    Ok(selectors
        .slice()
        .iter()
        .filter_map(|selector| selector_specificity_if_matches(selector, &element, &mut caches))
        .max()
        .map(|specificity| SelectorMatch { specificity }))
}

pub(crate) fn selector_specificity_if_matches(
    selector: &parser::Selector<AcaciaSelector>,
    element: &UiElement<'_>,
    caches: &mut SelectorCaches,
) -> Option<u32> {
    let mut context = MatchingContext::new(
        MatchingMode::Normal,
        None,
        caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    );
    matches_selector(selector, 0, None, element, &mut context).then(|| selector.specificity())
}

#[derive(Clone, Copy)]
pub struct UiElement<'a> {
    pub dom: &'a dyn DomAccess,
    pub index: u32,
}

impl<'a> fmt::Debug for UiElement<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UiElement")
            .field("index", &self.index)
            .finish()
    }
}

impl<'a> PartialEq for UiElement<'a> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(
            self.dom as *const dyn DomAccess,
            other.dom as *const dyn DomAccess,
        ) && self.index == other.index
    }
}

impl<'a> Eq for UiElement<'a> {}

impl<'a> Element for UiElement<'a> {
    type Impl = AcaciaSelector;

    fn opaque(&self) -> selectors::OpaqueElement {
        selectors::OpaqueElement::new(self)
    }

    fn parent_element(&self) -> Option<Self> {
        let parent_idx = self.dom.parent_idx(self.index)?;
        Some(UiElement {
            dom: self.dom,
            index: parent_idx,
        })
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }

    fn is_pseudo_element(&self) -> bool {
        false
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        let parent_idx = self.dom.parent_idx(self.index)?;
        let pos = element_child_position(self.dom, parent_idx, self.index)?;
        if pos == 0 {
            return None;
        }
        Some(UiElement {
            dom: self.dom,
            index: self.dom.child_at(parent_idx, pos - 1)?,
        })
    }

    fn next_sibling_element(&self) -> Option<Self> {
        let parent_idx = self.dom.parent_idx(self.index)?;
        let pos = element_child_position(self.dom, parent_idx, self.index)?;
        if pos + 1 >= self.dom.child_count(parent_idx) {
            return None;
        }
        Some(UiElement {
            dom: self.dom,
            index: self.dom.child_at(parent_idx, pos + 1)?,
        })
    }

    fn first_element_child(&self) -> Option<Self> {
        self.dom.child_at(self.index, 0).map(|child_idx| UiElement {
            dom: self.dom,
            index: child_idx,
        })
    }

    fn is_html_element_in_html_document(&self) -> bool {
        false
    }

    fn has_local_name(&self, local_name: &<Self::Impl as SelectorImpl>::BorrowedLocalName) -> bool {
        self.dom.tag(self.index) == local_name
    }

    fn has_namespace(&self, _ns: &<Self::Impl as SelectorImpl>::BorrowedNamespaceUrl) -> bool {
        true
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.dom.tag(self.index) == other.dom.tag(other.index)
    }

    fn attr_matches(
        &self,
        _ns: &NamespaceConstraint<&<Self::Impl as SelectorImpl>::NamespaceUrl>,
        local_name: &<Self::Impl as SelectorImpl>::LocalName,
        operation: &AttrSelectorOperation<&<Self::Impl as SelectorImpl>::AttrValue>,
    ) -> bool {
        self.dom
            .attribute(self.index, local_name.as_str())
            .is_some_and(|value| operation.eval_str(value))
    }

    fn match_non_ts_pseudo_class(
        &self,
        pc: &<Self::Impl as SelectorImpl>::NonTSPseudoClass,
        _context: &mut MatchingContext<'_, Self::Impl>,
    ) -> bool {
        match pc {
            PseudoClass::Hover => self
                .dom
                .pseudo_state(self.index)
                .contains(PseudoState::HOVER),
            PseudoClass::Active => self
                .dom
                .pseudo_state(self.index)
                .contains(PseudoState::ACTIVE),
            PseudoClass::Focus => self
                .dom
                .pseudo_state(self.index)
                .contains(PseudoState::FOCUS),
            PseudoClass::FirstChild => {
                if let Some(parent_idx) = self.dom.parent_idx(self.index) {
                    self.dom.child_at(parent_idx, 0) == Some(self.index)
                } else {
                    true
                }
            }
            PseudoClass::LastChild => {
                if let Some(parent_idx) = self.dom.parent_idx(self.index) {
                    self.dom
                        .child_count(parent_idx)
                        .checked_sub(1)
                        .and_then(|position| self.dom.child_at(parent_idx, position))
                        == Some(self.index)
                } else {
                    true
                }
            }
            PseudoClass::Checked => self.dom.is_checked(self.index),
            PseudoClass::Disabled => self.dom.is_disabled(self.index),
            PseudoClass::State(state) => self.dom.has_custom_state(self.index, *state),
        }
    }

    fn match_pseudo_element(
        &self,
        _pe: &<Self::Impl as SelectorImpl>::PseudoElement,
        _context: &mut MatchingContext<'_, Self::Impl>,
    ) -> bool {
        false
    }

    fn apply_selector_flags(&self, _flags: ElementSelectorFlags) {}

    fn is_link(&self) -> bool {
        false
    }

    fn is_html_slot_element(&self) -> bool {
        false
    }

    fn has_id(
        &self,
        id: &<Self::Impl as SelectorImpl>::Identifier,
        _case_sensitivity: CaseSensitivity,
    ) -> bool {
        self.dom
            .id(self.index)
            .is_some_and(|own_id| own_id == id.as_str())
    }

    fn has_class(
        &self,
        name: &<Self::Impl as SelectorImpl>::Identifier,
        _case_sensitivity: CaseSensitivity,
    ) -> bool {
        self.dom
            .classes(self.index)
            .iter()
            .any(|c| c.as_str() == name.as_str())
    }

    fn has_custom_state(&self, _name: &<Self::Impl as SelectorImpl>::Identifier) -> bool {
        false
    }

    fn is_empty(&self) -> bool {
        !self.dom.has_content(self.index)
    }

    fn is_root(&self) -> bool {
        self.dom.parent_idx(self.index).is_none()
    }

    fn is_part(&self, _name: &<Self::Impl as SelectorImpl>::Identifier) -> bool {
        false
    }

    fn imported_part(
        &self,
        _name: &<Self::Impl as SelectorImpl>::Identifier,
    ) -> Option<<Self::Impl as SelectorImpl>::Identifier> {
        None
    }

    fn add_element_unique_hashes(&self, _filter: &mut selectors::bloom::BloomFilter) -> bool {
        false
    }
}

fn element_child_position(dom: &dyn DomAccess, parent: u32, child: u32) -> Option<usize> {
    (0..dom.child_count(parent)).find(|position| dom.child_at(parent, *position) == Some(child))
}
