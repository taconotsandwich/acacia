//! Matching an authored selector against a mounted tree.
//!
//! The `selectors` crate does the matching; this module supplies everything it
//! has to be told. [`DomAccess`] is the whole of what a tree has to answer to
//! be matched against -- structure, identity, and the runtime facts a rule can
//! ask about -- and [`UiElement`] is one node of such a tree wearing the shape
//! the matcher expects. The atoms a parsed selector is built from live in
//! [`atoms`], and the pseudo-classes and pseudo-elements an author may write
//! live in [`authored`].

mod atoms;
mod authored;

use std::fmt;

use acacia_ui_api::UiStateId;
use cssparser::{Parser, ParserInput};
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};
use selectors::matching::{matches_selector, ElementSelectorFlags};
use selectors::parser::{self, ParseRelative, SelectorImpl};
use selectors::Element;
use selectors::SelectorList;

pub use atoms::{AcaciaSelector, AtomIdent, AtomNs, AttrValue};
pub use authored::{PseudoClass, PseudoElement, SelectorParser};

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

    /// The value the document gave this attribute, ignoring anything a runtime
    /// surface has written over it.
    ///
    /// This is what `content: attr(name)` reads. Keeping it separate from
    /// [`Self::attribute`] is what stops a derived box from becoming a channel
    /// for arbitrary runtime writes: a selector asks what an element is now,
    /// while a box's content is settled by the document that derived it.
    /// Defaults to nothing, so a tree that carries no authored attributes
    /// resolves every `attr()` to the empty string.
    fn authored_attribute(&self, _idx: u32, _name: &str) -> Option<&str> {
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

    /// Whether the node's control is neither on nor off, answering
    /// `:indeterminate`. A checkbox left in the mixed state is not checked and
    /// is not unchecked, so it is the one control state `:checked` and its
    /// negation both refuse. Defaults to `false`.
    fn is_indeterminate(&self, _idx: u32) -> bool {
        false
    }

    /// Whether the element is one of the records its parent has selected,
    /// answering `:selected`. What is selected is held by the element that
    /// selects, so this is a question about the parent that the child is the
    /// answer to. Defaults to `false`.
    fn is_selected(&self, _idx: u32) -> bool {
        false
    }

    /// Whether the field is showing its placeholder rather than text it holds,
    /// answering `:placeholder-shown`. The hint is derived per frame and never
    /// enters the document, so nothing but the runtime can answer this.
    /// Defaults to `false`.
    fn is_placeholder_shown(&self, _idx: u32) -> bool {
        false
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
    // A rule written for a fragment of an element is not a rule about the
    // element: `p::selection` says what the selected text inside a paragraph
    // looks like and nothing at all about the paragraph.
    if selector.pseudo_element().is_some() {
        return None;
    }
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

/// The specificity of one selector that both names `slot` and matches
/// `element`, or `None` when it does neither.
///
/// A pseudo-element is styled through the element it hangs off: the compound
/// before `::` is matched against that element, and the pseudo-element itself
/// is consumed rather than asked about, because the caller has already said
/// which slot it is resolving. A selector naming a different slot, or naming
/// none at all, is not a rule about this fragment.
pub(crate) fn pseudo_element_specificity_if_matches(
    selector: &parser::Selector<AcaciaSelector>,
    slot: PseudoElement,
    element: &UiElement<'_>,
    caches: &mut SelectorCaches,
) -> Option<u32> {
    if selector.pseudo_element() != Some(&slot) {
        return None;
    }
    let mut context = MatchingContext::new(
        MatchingMode::ForStatelessPseudoElement,
        None,
        caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    );
    matches_selector(selector, 0, None, element, &mut context).then(|| selector.specificity())
}

/// One node of a matched tree, wearing the shape the matcher expects.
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
            PseudoClass::FocusVisible => self
                .dom
                .pseudo_state(self.index)
                .contains(PseudoState::FOCUS_VISIBLE),
            PseudoClass::FocusWithin => self
                .dom
                .pseudo_state(self.index)
                .contains(PseudoState::FOCUS_WITHIN),
            PseudoClass::Checked => self.dom.is_checked(self.index),
            PseudoClass::Indeterminate => self.dom.is_indeterminate(self.index),
            PseudoClass::Disabled => self.dom.is_disabled(self.index),
            PseudoClass::Selected => self.dom.is_selected(self.index),
            PseudoClass::PlaceholderShown => self.dom.is_placeholder_shown(self.index),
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
