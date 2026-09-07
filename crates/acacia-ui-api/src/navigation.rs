//! Focus movement, scrolling, selection, and popup placement vocabulary.

use crate::style::UiLengthPercentage;

crate::abi_enum! {
    /// Direction sequential or spatial focus movement travels in.
    pub enum UiFocusDirection {
        /// The next element in authored order.
        Next = 0,
        /// The previous element in authored order.
        Previous = 1,
        /// Spatially left.
        Left = 2,
        /// Spatially right.
        Right = 3,
        /// Spatially up.
        Up = 4,
        /// Spatially down.
        Down = 5,
    }
}

crate::abi_enum! {
    /// Where a scrolled element comes to rest inside its viewport.
    pub enum UiScrollAlignment {
        /// Against the start edge.
        Start = 0,
        /// Centered.
        Center = 1,
        /// Against the end edge.
        End = 2,
        /// The nearest edge, scrolling as little as possible.
        Nearest = 3,
    }
}

crate::abi_enum! {
    /// How many records a collection control may have selected.
    pub enum UiSelectionMode {
        /// Selection is not offered.
        None = 0,
        /// At most one record.
        Single = 1,
        /// Any number of records.
        Multiple = 2,
    }
}

/// The authored attribute an element declares its selection mode with.
pub const SELECTION_MODE_ATTRIBUTE: &str = "selection-mode";

impl UiSelectionMode {
    /// The selection facet of an authored control or collection view.
    pub fn for_element(tag: &str, mode: Option<&str>, multiple: Option<&str>) -> Self {
        if tag == "select" && multiple.is_some_and(|value| value != "false") {
            return Self::Multiple;
        }
        match mode {
            Some(mode) => Self::from_authored(Some(mode)),
            None if tag == "select" => Self::Single,
            None => Self::None,
        }
    }

    /// The word an author writes to declare this mode, or `None` for the mode
    /// an element that declares nothing has.
    pub const fn authored(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Single => Some("single"),
            Self::Multiple => Some("multiple"),
        }
    }

    /// The selection offered by an element and its authored mode.
    pub fn for_element(tag: &str, value: Option<&str>, _multiple: Option<&str>) -> Self {
        if tag == "tabs" {
            Self::Single
        } else {
            Self::from_authored(value)
        }
    }

    /// The mode `value` declares.
    ///
    /// An element that declares nothing, or a word this engine does not know,
    /// selects nothing: a mode is never guessed from what an element looks
    /// like. Compiling a document and mounting one read the same words, so an
    /// author who is told a selection binding needs a mode writes the word the
    /// runtime then recognizes.
    pub fn from_authored(value: Option<&str>) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|mode| mode.authored() == value)
            .unwrap_or(Self::None)
    }
}

crate::abi_enum! {
    /// Which side of its anchor a popup opens on.
    pub enum UiPopupSide {
        /// Above the anchor.
        Top = 0,
        /// Right of the anchor.
        Right = 1,
        /// Below the anchor.
        Bottom = 2,
        /// Left of the anchor.
        Left = 3,
    }
}

crate::abi_enum! {
    /// How a popup lines up along its anchor's cross axis.
    pub enum UiPopupAlignment {
        /// Against the start edge.
        Start = 0,
        /// Centered.
        Center = 1,
        /// Against the end edge.
        End = 2,
    }
}

crate::abi_record! {
    /// Where a popup opens relative to its anchor.
    pub struct UiPopupPlacement {
        /// Anchor side the popup opens on.
        pub side: UiPopupSide,
        /// Cross-axis alignment against the anchor.
        pub alignment: UiPopupAlignment,
        /// Extra offset along the anchor side.
        pub offset: UiLengthPercentage,
    }
}

crate::abi_enum! {
    /// Why a popup opened.
    pub enum UiPopupOpenReason {
        /// A presentation command opened it.
        Programmatic = 0,
        /// Its owner was invoked.
        Invoke = 1,
        /// A context-menu pointer gesture opened it.
        ContextPointer = 2,
        /// Its owner received focus.
        Focus = 3,
        /// Its owner was hovered.
        Hover = 4,
    }
}

crate::abi_enum! {
    /// Why a popup closed.
    pub enum UiPopupCloseReason {
        /// A presentation command closed it.
        Programmatic = 0,
        /// The popup submitted a result.
        Submit = 1,
        /// The popup was cancelled.
        Cancel = 2,
        /// A pointer press landed outside it.
        ClickAway = 3,
        /// Escape was pressed.
        Escape = 4,
        /// Focus left the popup.
        FocusLost = 5,
        /// Its owner was unmounted.
        OwnerUnmounted = 6,
        /// Another popup replaced it.
        Replaced = 7,
    }
}

#[cfg(test)]
#[path = "tests/navigation/mod.rs"]
mod tests;
