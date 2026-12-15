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

use acacia_ui_api::UIStateId;
use cssparser::{Parser, ToCss};
use selectors::parser::{self, NonTSPseudoClass};

use super::atoms::AcaciaSelector;
use crate::custom_state::{custom_state_name, intern_custom_state};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// A control that can be disabled and is currently enabled.
    Enabled,
    /// An element whose content cannot be edited by the user.
    ReadOnly,
    /// A text control whose content can be edited by the user.
    ReadWrite,
    /// A range-limited control whose value lies within its bounds.
    InRange,
    /// A range-limited control whose value lies outside its bounds.
    OutOfRange,
    /// A control that is the default among a set of similar controls.
    Default,
    /// A `details`, `dialog`, or `select` currently in its open state.
    Open,
    /// An open `[popover]` element in the top layer.
    PopoverOpen,
    /// A `dialog` currently shown as a modal dialog.
    Modal,
    /// A field displaying its placeholder instead of text it holds.
    PlaceholderShown,
    /// `:link`: an `<a>` or `<area>` with an `href`. Nothing is ever visited
    /// here, so every link is unvisited.
    Link,
    /// `:any-link`: an `<a>` or `<area>` with an `href`, visited or not.
    AnyLink,
    /// `:state(name)`, carrying the identifier the name was interned under
    /// rather than the name itself, so matching compares two numbers and the
    /// state a runtime surface set is the state the selector asks about.
    State(#[serde(with = "super::state_name")] UIStateId),
    /// `:dir()`, holding the identifier written, ASCII lowercased: an element
    /// whose directionality (HTML "the directionality") is the one named.
    /// Selectors 4 §7.1 keeps an identifier other than `ltr` or `rtl` valid,
    /// matching nothing.
    Dir(String),
    /// `:lang()`, holding the language ranges written: an element whose
    /// content language matches one of them (Selectors 4 §7.2).
    Lang(Vec<String>),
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
            PseudoClass::Enabled => dest.write_str(":enabled"),
            PseudoClass::ReadOnly => dest.write_str(":read-only"),
            PseudoClass::ReadWrite => dest.write_str(":read-write"),
            PseudoClass::InRange => dest.write_str(":in-range"),
            PseudoClass::OutOfRange => dest.write_str(":out-of-range"),
            PseudoClass::Default => dest.write_str(":default"),
            PseudoClass::Open => dest.write_str(":open"),
            PseudoClass::PopoverOpen => dest.write_str(":popover-open"),
            PseudoClass::Modal => dest.write_str(":modal"),
            PseudoClass::PlaceholderShown => dest.write_str(":placeholder-shown"),
            PseudoClass::Link => dest.write_str(":link"),
            PseudoClass::AnyLink => dest.write_str(":any-link"),
            PseudoClass::State(state) => {
                // The identifier came from interning the name, so the store
                // still holds it and the canonical text an author reads back
                // is the name they wrote.
                let name = custom_state_name(*state).unwrap_or_default();
                dest.write_str(":state(")?;
                cssparser::serialize_identifier(&name, dest)?;
                dest.write_str(")")
            }
            PseudoClass::Dir(direction) => {
                dest.write_str(":dir(")?;
                cssparser::serialize_identifier(direction, dest)?;
                dest.write_str(")")
            }
            PseudoClass::Lang(ranges) => {
                dest.write_str(":lang(")?;
                for (index, range) in ranges.iter().enumerate() {
                    if index != 0 {
                        dest.write_str(", ")?;
                    }
                    // The empty range, which only an unknown language
                    // matches, has no spelling as an identifier.
                    if range.is_empty() {
                        cssparser::serialize_string(range, dest)?;
                    } else {
                        cssparser::serialize_identifier(range, dest)?;
                    }
                }
                dest.write_str(")")
            }
        }
    }
}

use crate::pseudo::PseudoState;

impl PseudoClass {
    pub(super) fn attribute_inputs(&self) -> &'static [&'static str] {
        match self {
            Self::Checked => &["checked", "value"],
            Self::Indeterminate => &["checked", "value", "max"],
            Self::Disabled | Self::Enabled => &["disabled"],
            Self::ReadOnly | Self::ReadWrite => &["type", "readonly", "disabled"],
            Self::InRange | Self::OutOfRange => &["type", "value", "min", "max"],
            Self::Open => &["open"],
            Self::PopoverOpen => &["popover"],
            Self::PlaceholderShown => &["placeholder", "type", "value"],
            Self::Link | Self::AnyLink => &["href"],
            Self::Default => &["type"],
            Self::Dir(_) => &["dir"],
            Self::Lang(_) => &["lang"],
            _ => &[],
        }
    }

    /// The interaction state this class reads, for the classes the input pass
    /// answers rather than the tree.
    pub(super) fn interaction(&self) -> Option<PseudoState> {
        match self {
            Self::Hover => Some(PseudoState::HOVER),
            Self::Active => Some(PseudoState::ACTIVE),
            Self::Focus => Some(PseudoState::FOCUS),
            Self::FocusVisible => Some(PseudoState::FOCUS_VISIBLE),
            Self::FocusWithin => Some(PseudoState::FOCUS_WITHIN),
            _ => None,
        }
    }
}

impl NonTSPseudoClass for PseudoClass {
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
/// own `content` says it does. `::selection` styles the selected run of text,
/// `::placeholder` styles derived placeholder text, `::backdrop` styles
/// the backdrop behind top-layer dialogs and popovers, and the
/// `::-acacia-scrollbar*` pseudo-elements style a scroll container's bars.
/// `::-acacia-tooltip` styles the hint an element's `title` attribute shows.
/// `::marker` styles the disclosure marker the engine draws for a `summary`,
/// and `::details-content` the body a `details` shows below its summary.
/// `::picker(select)` styles a select's picker, `::picker-icon` the arrow its
/// button draws, and `::checkmark` the mark a selected option shows.
/// `::-acacia-picker` styles the popup a color or date-like input picks in,
/// `::color-swatch` the colour a color input shows, and
/// `::file-selector-button` the button a file input draws.
/// `::slider-track`, `::slider-fill` and `::slider-thumb` style the pieces a
/// range input draws, the first two also those of a `progress`.
/// What they share is the only thing this type is for: each is addressed through
/// its element and is never matched as the element itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PseudoElement {
    /// The derived box before the element's own content.
    Before,
    /// The derived box after it.
    After,
    /// The style the selected run of the element's text is drawn in.
    Selection,
    /// The hint text derived for an empty text input.
    Placeholder,
    /// The backdrop layer rendered behind a top-layer element.
    Backdrop,
    /// A scroll container's scrollbar strip.
    Scrollbar,
    /// A scrollbar's draggable thumb.
    ScrollbarThumb,
    /// A scrollbar's track region.
    ScrollbarTrack,
    /// A scrollbar's end step buttons.
    ScrollbarButton,
    /// The corner where both axes' scrollbars meet.
    ScrollbarCorner,
    /// The UA hint tooltip shown for an element's `title` attribute.
    Tooltip,
    /// The disclosure marker drawn at the start of a `summary`.
    Marker,
    /// The body of a `details`: everything it shows below its summary.
    DetailsContent,
    /// A `select`'s picker, written `::picker(select)`: the popup that holds
    /// its options. Unlike the other parts it is a box of its own, so its
    /// rules style that box.
    Picker,
    /// The arrow a `select` draws at its end.
    PickerIcon,
    /// The mark an option of an `appearance: base-select` select shows while
    /// it is selected.
    Checkmark,
    /// The whole groove of a range input or a `progress`.
    SliderTrack,
    /// The part of the track up to the value of a range input or a
    /// `progress`.
    SliderFill,
    /// The handle a range input is dragged by.
    SliderThumb,
    /// The popup a color or date-like input picks its value in, written
    /// `::-acacia-picker`. Like a select's picker it is a box of its own.
    InputPicker,
    /// The colour a color input shows (CSS Forms 1).
    ColorSwatch,
    /// The button a file input draws before the files it holds (CSS
    /// Pseudo-Elements 4). The runtime lays it out as the input's box in
    /// the `::before` position, which an input has no other use for.
    FileSelectorButton,
}

impl PseudoElement {
    /// Every pseudo-element, in the order they are named above.
    pub const ALL: [PseudoElement; 22] = [
        PseudoElement::Before,
        PseudoElement::After,
        PseudoElement::Selection,
        PseudoElement::Placeholder,
        PseudoElement::Backdrop,
        PseudoElement::Scrollbar,
        PseudoElement::ScrollbarThumb,
        PseudoElement::ScrollbarTrack,
        PseudoElement::ScrollbarButton,
        PseudoElement::ScrollbarCorner,
        PseudoElement::Tooltip,
        PseudoElement::Marker,
        PseudoElement::DetailsContent,
        PseudoElement::Picker,
        PseudoElement::PickerIcon,
        PseudoElement::Checkmark,
        PseudoElement::SliderTrack,
        PseudoElement::SliderFill,
        PseudoElement::SliderThumb,
        PseudoElement::InputPicker,
        PseudoElement::ColorSwatch,
        PseudoElement::FileSelectorButton,
    ];

    /// The pseudo-elements that are derived boxes, in the order their boxes
    /// paint.
    pub const BOXES: [PseudoElement; 2] = [PseudoElement::Before, PseudoElement::After];

    /// The pseudo-elements resolved as full-style parts without layout boxes.
    pub const PARTS: &'static [PseudoElement] = &[
        PseudoElement::Backdrop,
        PseudoElement::Scrollbar,
        PseudoElement::ScrollbarThumb,
        PseudoElement::ScrollbarTrack,
        PseudoElement::ScrollbarButton,
        PseudoElement::ScrollbarCorner,
        PseudoElement::Marker,
        PseudoElement::DetailsContent,
        PseudoElement::PickerIcon,
        PseudoElement::Checkmark,
        PseudoElement::SliderTrack,
        PseudoElement::SliderFill,
        PseudoElement::SliderThumb,
        PseudoElement::ColorSwatch,
    ];

    /// Where this slot's box sits among its owner's children, or `None` when
    /// the slot derives no box. `usize::MAX` is past every child, which is
    /// what makes `::after` the last one however many the owner has.
    pub fn box_index(self) -> Option<usize> {
        match self {
            PseudoElement::Before => Some(0),
            PseudoElement::After => Some(usize::MAX),
            PseudoElement::Selection
            | PseudoElement::Placeholder
            | PseudoElement::Backdrop
            | PseudoElement::Scrollbar
            | PseudoElement::ScrollbarThumb
            | PseudoElement::ScrollbarTrack
            | PseudoElement::ScrollbarButton
            | PseudoElement::ScrollbarCorner
            | PseudoElement::Tooltip
            | PseudoElement::Marker
            | PseudoElement::DetailsContent
            | PseudoElement::Picker
            | PseudoElement::PickerIcon
            | PseudoElement::Checkmark
            | PseudoElement::SliderTrack
            | PseudoElement::SliderFill
            | PseudoElement::SliderThumb
            | PseudoElement::InputPicker
            | PseudoElement::ColorSwatch
            | PseudoElement::FileSelectorButton => None,
        }
    }

    /// The name an author writes for this pseudo-element.
    pub fn css_name(self) -> &'static str {
        match self {
            PseudoElement::Before => "::before",
            PseudoElement::After => "::after",
            PseudoElement::Selection => "::selection",
            PseudoElement::Placeholder => "::placeholder",
            PseudoElement::Backdrop => "::backdrop",
            PseudoElement::Scrollbar => "::-acacia-scrollbar",
            PseudoElement::ScrollbarThumb => "::-acacia-scrollbar-thumb",
            PseudoElement::ScrollbarTrack => "::-acacia-scrollbar-track",
            PseudoElement::ScrollbarButton => "::-acacia-scrollbar-button",
            PseudoElement::ScrollbarCorner => "::-acacia-scrollbar-corner",
            PseudoElement::Tooltip => "::-acacia-tooltip",
            PseudoElement::Marker => "::marker",
            PseudoElement::DetailsContent => "::details-content",
            PseudoElement::Picker => "::picker(select)",
            PseudoElement::PickerIcon => "::picker-icon",
            PseudoElement::Checkmark => "::checkmark",
            PseudoElement::SliderTrack => "::slider-track",
            PseudoElement::SliderFill => "::slider-fill",
            PseudoElement::SliderThumb => "::slider-thumb",
            PseudoElement::InputPicker => "::-acacia-picker",
            PseudoElement::ColorSwatch => "::color-swatch",
            PseudoElement::FileSelectorButton => "::file-selector-button",
        }
    }
}

impl ToCss for PseudoElement {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        dest.write_str(self.css_name())
    }
}

impl parser::PseudoElement for PseudoElement {
    /// Selectors 4 §3.6.3 lets the user action pseudo-classes, and the logical
    /// combinations of them, follow any pseudo-element.
    fn accepts_state_pseudo_classes(&self) -> bool {
        true
    }

    /// CSS Pseudo-Elements 4 §5 and the HTML rendering section make these two
    /// element-backed: every pseudo-class may follow them.
    fn parses_as_element_backed(&self) -> bool {
        matches!(self, Self::Picker | Self::DetailsContent)
    }
}

pub struct SelectorParser;

impl<'i> parser::Parser<'i> for SelectorParser {
    type Impl = AcaciaSelector;
    type Error = selectors::parser::SelectorParseErrorKind;

    fn parse_is_and_where(&self) -> bool {
        true
    }

    fn parse_has(&self) -> bool {
        true
    }

    fn parse_nth_child_of(&self) -> bool {
        true
    }

    fn parse_non_ts_pseudo_class(&self, name: &str) -> Result<PseudoClass, cssparser::ParseError<Self::Error>> {
        match name.to_ascii_lowercase().as_str() {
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
            "enabled" => Ok(PseudoClass::Enabled),
            "read-only" => Ok(PseudoClass::ReadOnly),
            "read-write" => Ok(PseudoClass::ReadWrite),
            "in-range" => Ok(PseudoClass::InRange),
            "out-of-range" => Ok(PseudoClass::OutOfRange),
            "default" => Ok(PseudoClass::Default),
            "open" => Ok(PseudoClass::Open),
            "popover-open" => Ok(PseudoClass::PopoverOpen),
            "modal" => Ok(PseudoClass::Modal),
            "placeholder-shown" => Ok(PseudoClass::PlaceholderShown),
            "link" => Ok(PseudoClass::Link),
            "any-link" => Ok(PseudoClass::AnyLink),
            _ => Err(cssparser::ParseError::custom(
                selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement,
            )),
        }
    }

    /// The functional pseudo-classes: `:state()`, `:dir()` and `:lang()`.
    ///
    /// A `:state()` name is interned as it is parsed, so the rule carries the
    /// same identifier the presentation surface is given for that name and
    /// matching never compares strings. `:state()` and `:dir()` take one
    /// identifier, and `:lang()` a comma-separated list of language ranges,
    /// each an identifier or a string (Selectors 4 §7.2). Anything else inside
    /// them is refused, and the rule carrying it is dropped with the
    /// diagnostic every unsupported selector gets.
    fn parse_non_ts_functional_pseudo_class(
        &self,
        name: &str,
        parser: &mut Parser<'i>,
        _after_part: bool,
    ) -> Result<PseudoClass, cssparser::ParseError<Self::Error>> {
        match name.to_ascii_lowercase().as_str() {
            "state" => {
                let state = parser.expect_ident()?.as_ref().to_owned();
                Ok(PseudoClass::State(intern_custom_state(&state)))
            }
            "dir" => Ok(PseudoClass::Dir(parser.expect_ident()?.to_ascii_lowercase())),
            "lang" => parser
                .parse_comma_separated(|range| {
                    range
                        .expect_ident_or_string()
                        .map(|range| range.as_ref().to_owned())
                        .map_err(Into::into)
                })
                .map(PseudoClass::Lang),
            _ => Err(cssparser::ParseError::custom(
                selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement,
            )),
        }
    }

    /// The pseudo-elements this engine supports, and nothing else.
    fn parse_pseudo_element(&self, name: &str) -> Result<PseudoElement, cssparser::ParseError<Self::Error>> {
        match name.to_ascii_lowercase().as_str() {
            "before" => Ok(PseudoElement::Before),
            "after" => Ok(PseudoElement::After),
            "selection" => Ok(PseudoElement::Selection),
            "placeholder" => Ok(PseudoElement::Placeholder),
            "backdrop" => Ok(PseudoElement::Backdrop),
            "-acacia-scrollbar" => Ok(PseudoElement::Scrollbar),
            "-acacia-scrollbar-thumb" => Ok(PseudoElement::ScrollbarThumb),
            "-acacia-scrollbar-track" => Ok(PseudoElement::ScrollbarTrack),
            "-acacia-scrollbar-button" => Ok(PseudoElement::ScrollbarButton),
            "-acacia-scrollbar-corner" => Ok(PseudoElement::ScrollbarCorner),
            "-acacia-tooltip" => Ok(PseudoElement::Tooltip),
            "marker" => Ok(PseudoElement::Marker),
            "details-content" => Ok(PseudoElement::DetailsContent),
            "picker-icon" => Ok(PseudoElement::PickerIcon),
            "checkmark" => Ok(PseudoElement::Checkmark),
            "slider-track" => Ok(PseudoElement::SliderTrack),
            "slider-fill" => Ok(PseudoElement::SliderFill),
            "slider-thumb" => Ok(PseudoElement::SliderThumb),
            "-acacia-picker" => Ok(PseudoElement::InputPicker),
            "color-swatch" => Ok(PseudoElement::ColorSwatch),
            "file-selector-button" => Ok(PseudoElement::FileSelectorButton),
            _ => Err(cssparser::ParseError::custom(
                selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement,
            )),
        }
    }

    /// `::picker(select)`, the one functional pseudo-element: `select` is the
    /// only element with a picker, so it is the only argument accepted.
    fn parse_functional_pseudo_element(
        &self,
        name: &str,
        arguments: &mut Parser<'i>,
    ) -> Result<PseudoElement, cssparser::ParseError<Self::Error>> {
        if name.eq_ignore_ascii_case("picker") && arguments.expect_ident()?.eq_ignore_ascii_case("select") {
            return Ok(PseudoElement::Picker);
        }
        Err(cssparser::ParseError::custom(
            selectors::parser::SelectorParseErrorKind::UnsupportedPseudoClassOrElement,
        ))
    }
}
