//! Property identifiers the UI itself assigns, and what may be done with them.
//!
//! One identifier space names everything about an element that can be read,
//! written, bound, or reported as changed. Style longhands occupy the low
//! blocks and are assigned by the style registry; the identifiers here name
//! element state, which no stylesheet declares.

use crate::ids::UIPropertyId;
use crate::style::UIPropertyValueKind;

/// What may be done with one property.
///
/// A property is a row of data, and so is what it allows: a surface asks the
/// row instead of knowing which properties it may touch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UIPropertyAccess(u8);

impl UIPropertyAccess {
    /// Nothing may be done with the property from outside the engine.
    pub const NONE: Self = Self(0);
    /// Its value may be read back.
    pub const READ: Self = Self(1);
    /// Its value may be written.
    pub const WRITE: Self = Self(1 << 1);
    /// An authored binding may drive it.
    pub const BIND: Self = Self(1 << 2);
    /// Its value may move between two values over time.
    pub const ANIMATE: Self = Self(1 << 3);
    /// Its value may be taken away again, leaving the property holding
    /// nothing: a longhand falls back to the cascade, and a selection selects
    /// nothing. State that always holds something, as a checkbox is checked or
    /// it is not, does not allow it.
    pub const CLEAR: Self = Self(1 << 4);

    /// This access together with `other`.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether everything in `wanted` is allowed.
    pub const fn allows(self, wanted: Self) -> bool {
        self.0 & wanted.0 == wanted.0
    }
}

/// One property of element state.
pub struct UIStateProperty {
    /// The property's stable identifier.
    pub id: UIPropertyId,
    /// The name an author and a generated surface spell the property by.
    pub name: &'static str,
    /// The value kinds the property takes.
    pub kinds: &'static [UIPropertyValueKind],
    /// What may be done with the property.
    pub access: UIPropertyAccess,
}

impl UIStateProperty {
    /// The state property `id` names, or `None` when it names none.
    pub fn find(id: UIPropertyId) -> Option<&'static Self> {
        STATE_PROPERTIES.iter().find(|row| row.id == id)
    }
}

/// Declare the element state block: one constant and one table row a property.
macro_rules! state_properties {
    ($(
        $(#[$doc:meta])*
        $constant:ident = $id:literal, $name:literal, [$($kind:ident),+], $($access:ident)|+;
    )*) => {
        /// Element state: identifiers 1000 to 1099.
        impl UIPropertyId {
            $($(#[$doc])* pub const $constant: Self = Self::new($id);)*
        }

        /// Every element state property, ordered by identifier.
        pub const STATE_PROPERTIES: &[UIStateProperty] = &[
            $(UIStateProperty {
                id: UIPropertyId::$constant,
                name: $name,
                kinds: &[$(UIPropertyValueKind::$kind),+],
                access: UIPropertyAccess::NONE$(.with(UIPropertyAccess::$access))+,
            },)*
        ];
    };
}

state_properties! {
    /// The element's text content.
    TEXT = 1000, "text", [String], READ | WRITE | BIND;
    /// The value a control holds.
    VALUE = 1001, "value", [Number, String], READ | WRITE | BIND;
    /// The position of the selected item.
    SELECTED_INDEX = 1002, "selected-index", [Integer], READ | WRITE | CLEAR | BIND;
    /// The keys of every selected item.
    SELECTED_KEYS = 1003, "selected-keys", [CollectionKeyList],
        READ | WRITE | CLEAR | BIND;
    /// Whether a two-state control is checked.
    CHECKED = 1004, "checked", [Boolean], READ | WRITE | BIND;
    /// The key of the selected item.
    SELECTED_KEY = 1005, "selected-key", [CollectionKey], READ | WRITE | CLEAR | BIND;
    /// Whether the element takes input.
    ENABLED = 1006, "enabled", [Boolean], READ | WRITE | BIND;
    /// Whether the element carries the HTML `hidden` attribute.
    HIDDEN = 1007, "hidden", [Boolean], READ | WRITE | BIND;
    /// Whether a disclosure or split pane is expanded.
    EXPANDED = 1008, "expanded", [Boolean], WRITE | BIND;
    /// Whether a text field refuses edits while keeping focus and selection.
    READ_ONLY = 1009, "readonly", [Boolean], WRITE | BIND;
    /// Hint for what virtual keyboard or characters a text field expects.
    INPUT_MODE = 1010, "input-mode", [String], WRITE | BIND;
    /// The element's image source.
    IMAGE = 1011, "image", [AssetId], WRITE | BIND;
    /// The class name a binding puts on the element. A class is added and
    /// removed by name, which is a verb of its own rather than a value to set.
    CLASS = 1012, "class", [String], BIND;
    /// The stroke geometry of an SVG path element.
    PATH_DATA = 1013, "path", [String], WRITE | BIND;
    /// The keys the focused element handles itself.
    KEY_CLAIMS = 1014, "key-claims", [String], WRITE | BIND;
    /// How far the element's content is scrolled, in local pixels.
    SCROLL_OFFSET = 1015, "scroll-offset", [Position2], WRITE;
    /// The element's box.
    RECT = 1016, "rect", [Rect], READ;
    /// Whether the element contains keyboard focus.
    FOCUS_WITHIN = 1017, "focus-within", [Boolean], READ;
    /// The width of an SVG path stroke, in local pixels.
    STROKE_WIDTH = 1018, "stroke-width", [Number], BIND;
    /// An input's value as a number: a number field's and a range
    /// control's value, and a date-like input's value read as the number its
    /// type converts it to (HTML `valueAsNumber`). Absent while it holds
    /// none, where HTML reads NaN; clearing it empties the value.
    VALUE_AS_NUMBER = 1019, "value-as-number", [Number], READ | WRITE | CLEAR | BIND;
    /// The files a file input holds, each a text key naming its path, in
    /// the order the user chose them (HTML `files`).
    FILES = 1020, "files", [CollectionKeyList], READ;
    /// Runs of a text field's value drawn in a class of their own: a syntax
    /// colour, a composition or a spelling mark. Each names a class the
    /// document's stylesheet selects on its own, which may set the colour,
    /// the weight and the decoration of the run.
    TEXT_RANGES = 1050, "text-ranges", [RangeList], WRITE;
    /// What a text field has selected: the range starts at the anchor, where
    /// the selection was begun, and ends at the focus, where the caret is, so
    /// a range selected leftwards ends before it starts. Offsets are UTF-8
    /// bytes of the value, and a selection names no class.
    TEXT_SELECTION = 1051, "text-selection", [Range], READ | WRITE;
}

#[cfg(test)]
#[path = "tests/property/mod.rs"]
mod tests;
