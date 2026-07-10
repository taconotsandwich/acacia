use std::fmt;

use cssparser::ToCss;
use precomputed_hash::PrecomputedHash;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::context::MatchingContext;
use selectors::matching::ElementSelectorFlags;
use selectors::parser::{self, NonTSPseudoClass, SelectorImpl};
use selectors::Element;

use crate::pseudo::PseudoState;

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
    fn children(&self, idx: u32) -> &[u32];

    fn inline_style(&self, _idx: u32) -> Option<&str> {
        None
    }

    fn inline_style_properties(&self, _idx: u32) -> Vec<(String, String)> {
        Vec::new()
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PseudoElement {}

impl ToCss for PseudoElement {
    fn to_css<W: fmt::Write>(&self, _dest: &mut W) -> fmt::Result {
        match *self {}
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
        let siblings = self.dom.children(parent_idx);
        let pos = siblings.iter().position(|&c| c == self.index)?;
        if pos == 0 {
            return None;
        }
        Some(UiElement {
            dom: self.dom,
            index: siblings[pos - 1],
        })
    }

    fn next_sibling_element(&self) -> Option<Self> {
        let parent_idx = self.dom.parent_idx(self.index)?;
        let siblings = self.dom.children(parent_idx);
        let pos = siblings.iter().position(|&c| c == self.index)?;
        if pos + 1 >= siblings.len() {
            return None;
        }
        Some(UiElement {
            dom: self.dom,
            index: siblings[pos + 1],
        })
    }

    fn first_element_child(&self) -> Option<Self> {
        let children = self.dom.children(self.index);
        children.first().map(|&child_idx| UiElement {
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
        _local_name: &<Self::Impl as SelectorImpl>::LocalName,
        _operation: &AttrSelectorOperation<&<Self::Impl as SelectorImpl>::AttrValue>,
    ) -> bool {
        false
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
                    let siblings = self.dom.children(parent_idx);
                    siblings.first() == Some(&self.index)
                } else {
                    true
                }
            }
            PseudoClass::LastChild => {
                if let Some(parent_idx) = self.dom.parent_idx(self.index) {
                    let siblings = self.dom.children(parent_idx);
                    siblings.last() == Some(&self.index)
                } else {
                    true
                }
            }
            PseudoClass::Checked => self.dom.is_checked(self.index),
            PseudoClass::Disabled => self.dom.is_disabled(self.index),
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
        self.dom.children(self.index).is_empty()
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
