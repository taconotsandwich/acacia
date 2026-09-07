//! The pseudo-classes and pseudo-elements an author may write, and the parser
//! that turns their names into them.
//!
//! A pseudo-class is a question about the element the rule is written on: what
//! the pointer is doing to it, where it sits among its siblings, what its
//! control holds. A pseudo-element is not a question at all -- it names a
//! second thing the element has, styled on its own and never matched as the
//! element itself. Both are closed sets: a name this engine does not implement
//! is refused at the parse, so a rule written against a selector nothing here
//! answers is dropped with a diagnostic rather than silently never matching.

use serde::{Deserialize, Serialize};
use std::fmt;

use acacia_ui_api::UiStateId;
use cssparser::{Parser, ToCss};
use selectors::parser::{self, NonTSPseudoClass};

use super::atoms::AcaciaSelector;
use crate::custom_state::{custom_state_name, intern_custom_state};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PseudoClass {
    Hover,
    Active,
    Focus,
    /// Focus the element is meant to advertise, rather than merely hold.
    FocusVisible,
    /// Focus sitting on the element or anywhere inside it.
    FocusWithin,
    FirstChild,
    LastChild,
    Checked,
    /// A control that is neither checked nor unchecked.
    Indeterminate,
    Disabled,
    /// A record its parent has selected.
    Selected,
    /// A field displaying its placeholder instead of text it holds.
    PlaceholderShown,
    /// `:state(name)`, carrying the identifier the name was interned under
    /// rather than the name itself, so matching compares two numbers and the
    /// state a runtime surface set is the state the selector asks about.
    State(#[serde(with = "super::state_name")] UiStateId),
}

impl ToCss for PseudoClass {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        match self {
            PseudoClass::Hover => dest.write_str(":hover"),
            PseudoClass::Active => dest.write_str(":active"),
            PseudoClass::Focus => dest.write_str(":focus"),
            PseudoClass::FocusVisible => dest.write_str(":focus-visible"),
            PseudoClass::FocusWithin => dest.write_str(":focus-within"),
            PseudoClass::FirstChild => dest.write_str(":first-child"),
            PseudoClass::LastChild => dest.write_str(":last-child"),
            PseudoClass::Checked => dest.write_str(":checked"),
            PseudoClass::Indeterminate => dest.write_str(":indeterminate"),
            PseudoClass::Disabled => dest.write_str(":disabled"),
            PseudoClass::Selected => dest.write_str(":selected"),
            PseudoClass::PlaceholderShown => dest.write_str(":placeholder-shown"),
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

    /// Every state an interaction puts the element in and takes it back out
    /// of. The matcher uses this to decide what a rule has to be rechecked
    /// against when an interaction ends, so a focus state that is derived from
    /// where focus sits counts exactly as `:focus` does.
    fn is_user_action_state(&self) -> bool {
        matches!(
            self,
            PseudoClass::Hover
                | PseudoClass::Active
                | PseudoClass::Focus
                | PseudoClass::FocusVisible
                | PseudoClass::FocusWithin
        )
    }
}

/// A second thing an element has, styled on its own.
///
/// Two of them are boxes the runtime derives: `::before` is the first box
/// inside the element and `::after` the last, and each exists only while its
/// own `content` says it does. The third is not a box at all -- `::selection`
/// is the style the selected run of the element's text is drawn in, which has
/// no box, no place in the layout tree and no children. What they share is the
/// only thing this type is for: each is addressed through its element and is
/// never matched as the element itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PseudoElement {
    /// The derived box before the element's own content.
    Before,
    /// The derived box after it.
    After,
    /// The style the selected run of the element's text is drawn in.
    Selection,
}

impl PseudoElement {
    /// Every pseudo-element, in the order they are named above.
    pub const ALL: [PseudoElement; 3] = [
        PseudoElement::Before,
        PseudoElement::After,
        PseudoElement::Selection,
    ];

    /// The pseudo-elements that are derived boxes, in the order their boxes
    /// paint.
    pub const BOXES: [PseudoElement; 2] = [PseudoElement::Before, PseudoElement::After];

    /// Where this slot's box sits among its owner's children, or `None` when
    /// the slot derives no box. `usize::MAX` is past every child, which is
    /// what makes `::after` the last one however many the owner has.
    pub fn box_index(self) -> Option<usize> {
        match self {
            PseudoElement::Before => Some(0),
            PseudoElement::After => Some(usize::MAX),
            PseudoElement::Selection => None,
        }
    }

    /// The name an author writes for this pseudo-element.
    pub fn css_name(self) -> &'static str {
        match self {
            PseudoElement::Before => "::before",
            PseudoElement::After => "::after",
            PseudoElement::Selection => "::selection",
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

pub struct SelectorParser;

impl<'i> parser::Parser<'i> for SelectorParser {
    type Impl = AcaciaSelector;
    type Error = selectors::parser::SelectorParseErrorKind<'i>;

    fn parse_non_ts_pseudo_class(
        &self,
        location: cssparser::SourceLocation,
        name: cssparser::CowRcStr<'i>,
    ) -> Result<PseudoClass, cssparser::ParseError<'i, Self::Error>> {
        match name.as_ref() {
            "hover" => Ok(PseudoClass::Hover),
            "active" => Ok(PseudoClass::Active),
            "focus" => Ok(PseudoClass::Focus),
            "focus-visible" => Ok(PseudoClass::FocusVisible),
            "focus-within" => Ok(PseudoClass::FocusWithin),
            "first-child" => Ok(PseudoClass::FirstChild),
            "last-child" => Ok(PseudoClass::LastChild),
            "checked" => Ok(PseudoClass::Checked),
            "indeterminate" => Ok(PseudoClass::Indeterminate),
            "disabled" => Ok(PseudoClass::Disabled),
            "selected" => Ok(PseudoClass::Selected),
            "placeholder-shown" => Ok(PseudoClass::PlaceholderShown),
            _ => Err(cssparser::ParseError {
                kind: cssparser::ParseErrorKind::Custom(
                    selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement(
                        name,
                    ),
                ),
                location,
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

    /// The three pseudo-elements this engine has, and nothing else.
    ///
    /// Every other name CSS defines -- `::first-line`, `::marker`,
    /// `::placeholder` and the rest -- is refused here, so a rule written
    /// against one is dropped with a diagnostic naming the selector instead of
    /// parsing into a rule that could never take effect.
    fn parse_pseudo_element(
        &self,
        location: cssparser::SourceLocation,
        name: cssparser::CowRcStr<'i>,
    ) -> Result<PseudoElement, cssparser::ParseError<'i, Self::Error>> {
        match name.as_ref() {
            "before" => Ok(PseudoElement::Before),
            "after" => Ok(PseudoElement::After),
            "selection" => Ok(PseudoElement::Selection),
            _ => Err(cssparser::ParseError {
                kind: cssparser::ParseErrorKind::Custom(
                    selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement(
                        name,
                    ),
                ),
                location,
            }),
        }
    }
}
