//! Focus movement, scrolling, selection, and popup placement vocabulary.

use crate::style::UILengthPercentage;

ui_enum! {
    /// Direction sequential or spatial focus movement travels in.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UIFocusDirection {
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

ui_enum! {
    /// Where a scrolled element comes to rest inside its viewport.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[non_exhaustive]
    pub enum UIScrollAlignment {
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

ui_enum! {
    /// How many records a collection control may have selected.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UISelectionMode {
        /// Selection is not offered.
        None = 0,
        /// At most one record.
        Single = 1,
        /// Any number of records.
        Multiple = 2,
    }
}

/// The authored attribute an element declares its selection mode with.
pub const SELECTION_MODE_ATTRIBUTE: &str = "aria-multiselectable";

impl UISelectionMode {
    /// The selection facet of an authored control or collection view.
    pub fn for_element(tag: &str, mode: Option<&str>, multiple: Option<&str>) -> Self {
        if tag == "acacia-tabs" {
            return Self::Single;
        }
        if tag == "select" {
            return if multiple.is_some_and(|value| value != "false") {
                Self::Multiple
            } else {
                Self::Single
            };
        }
        Self::from_authored(mode)
    }

    /// The word an author writes to declare this mode, or `None` for the mode
    /// an element that declares nothing has.
    pub const fn authored(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Single => Some("false"),
            Self::Multiple => Some("true"),
        }
    }

    /// The mode `value` declares.
    pub fn from_authored(value: Option<&str>) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|mode| mode.authored() == value)
            .unwrap_or(Self::None)
    }
}

ui_enum! {
    /// Which side of its anchor a popup opens on.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UIPopupSide {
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

ui_enum! {
    /// How a popup lines up along its anchor's cross axis.
    #[derive(serde::Serialize, serde::Deserialize)]
    pub enum UIPopupAlignment {
        /// Against the start edge.
        Start = 0,
        /// Centered.
        Center = 1,
        /// Against the end edge.
        End = 2,
    }
}

/// Where a popup opens relative to its anchor.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UIPopupPlacement {
    /// Anchor side the popup opens on.
    pub side: UIPopupSide,
    /// Cross-axis alignment against the anchor.
    pub alignment: UIPopupAlignment,
    /// Extra offset along the anchor side.
    pub offset: UILengthPercentage,
}

ui_enum! {
    /// Why a popup opened or closed.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[non_exhaustive]
    pub enum UIPopupReason {
        /// A presentation command opened or closed it.
        Programmatic = 0,
        /// Its owner was invoked.
        Invoke = 1,
        /// A context-menu pointer gesture opened it.
        ContextPointer = 2,
        /// Its owner received focus.
        Focus = 3,
        /// Its owner was hovered.
        Hover = 4,
        /// The popup submitted a result.
        Submit = 5,
        /// The popup was cancelled.
        Cancel = 6,
        /// A pointer press landed outside it.
        ClickAway = 7,
        /// Escape was pressed.
        Escape = 8,
        /// Focus left the popup.
        FocusLost = 9,
        /// Its owner was unmounted.
        OwnerUnmounted = 10,
        /// Another popup replaced it.
        Replaced = 11,
    }
}

#[cfg(test)]
#[path = "tests/navigation/mod.rs"]
mod tests;
