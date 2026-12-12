//! The value types of the interaction longhands.
//!
//! `pointer-events`, `user-select` and `cursor` are one concern: what a
//! pointer may do over a box and what it looks like while it is there. Each
//! answers a question routing asks before it does anything else -- may this
//! box be hit, may a selection start here, what shape does the pointer take --
//! so they are stated together rather than among the box longhands they were
//! written beside.

use serde::{Deserialize, Serialize};

/// Whether a control paints its built-in decoration. `None` leaves its box
/// and authored children visible, and preserves input, focus and semantics.
///
/// `None` is the initial value, as on the web: the UA sheet gives `Auto` to
/// the form controls and the split view, the elements that have decoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    Auto,
    None,
    /// A `select` drawn from parts an author can style: its picker is the
    /// authored one, its options show `::checkmark`, and everything else
    /// keeps what `Auto` draws. On any other element it is `Auto`.
    BaseSelect,
    /// Interoperable base appearance: renders controls from styleable
    /// pseudo-element parts (`::slider-track`, `::slider-fill`,
    /// `::slider-thumb`, `::checkmark`, `::picker-icon`, `::picker(select)`).
    Base,
}

/// Whether the pointer may hit this element's own box.
///
/// Inherited: setting `none` on an ancestor propagates `none` down to
/// descendants unless a descendant overrides it with `auto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerEvents {
    Auto,
    None,
}

/// What a pointer may select in a box.
///
/// `Auto` is what the content is: text a control holds is selectable, and
/// anything else has nothing to select. `Text` states that selection outright,
/// `All` takes the whole value in one press, and `None` refuses to start or
/// grow a selection at all -- a field still seats its caret, because refusing
/// selection is not refusing editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserSelect {
    Auto,
    None,
    Text,
    All,
}

/// CSS `cursor`: the shape the pointer takes over an element.
///
/// `Auto` is the absence of a preference rather than a shape: an element that
/// states it leaves the pointer as the platform draws it. `CursorNone` spells
/// CSS's `none`, which hides the pointer, and is a decision like any other.
/// `Image` is a picture instead of a shape, and comes last so the keywords
/// keep the indices compiled documents already store them under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Cursor {
    Auto,
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    Grab,
    Grabbing,
    NotAllowed,
    Wait,
    Progress,
    Help,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    ColResize,
    RowResize,
    CursorNone,
    Image(CursorImage),
}

impl Cursor {
    /// Every keyword `cursor` takes and the shape it spells, in the order the
    /// row publishes them.
    pub(crate) const KEYWORDS: [(&'static str, Cursor); 19] = [
        ("auto", Cursor::Auto),
        ("default", Cursor::Default),
        ("pointer", Cursor::Pointer),
        ("text", Cursor::Text),
        ("crosshair", Cursor::Crosshair),
        ("move", Cursor::Move),
        ("grab", Cursor::Grab),
        ("grabbing", Cursor::Grabbing),
        ("not-allowed", Cursor::NotAllowed),
        ("wait", Cursor::Wait),
        ("progress", Cursor::Progress),
        ("help", Cursor::Help),
        ("ew-resize", Cursor::EwResize),
        ("ns-resize", Cursor::NsResize),
        ("nesw-resize", Cursor::NeswResize),
        ("nwse-resize", Cursor::NwseResize),
        ("col-resize", Cursor::ColResize),
        ("row-resize", Cursor::RowResize),
        ("none", Cursor::CursorNone),
    ];

    /// The keyword that spells this shape, or `None` for a picture.
    pub(crate) fn keyword(&self) -> Option<&'static str> {
        Self::KEYWORDS
            .iter()
            .find(|(_, shape)| shape == self)
            .map(|(spelling, _)| *spelling)
    }
}

/// A picture the pointer takes, named by the catalog key `url` holds.
///
/// The hotspot is the pixel that points, counted from the picture's top-left
/// corner; `None` leaves it to the platform's convention, the top-left pixel.
/// `fallback` is always a keyword: it is the shape shown while the picture is
/// loading and wherever it cannot be drawn, so it has to be one that always
/// can.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorImage {
    pub url: String,
    pub hotspot: Option<[f32; 2]>,
    pub fallback: Box<Cursor>,
}

/// CSS `anchor-name`: `none` (empty) or one or more `<dashed-ident>` anchor names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorName(pub Vec<String>);

/// CSS `position-anchor`: which named anchor an anchored element binds to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionAnchor {
    #[default]
    Auto,
    None,
    Name(String),
}

/// CSS `nav-up`, `nav-right`, `nav-down`, `nav-left`: directional focus target (`auto | #id`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavTarget {
    #[default]
    Auto,
    Id(String),
}

/// Which side of the anchor `position-area` places an element on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl From<PositionSide> for acacia_ui_api::UiPopupSide {
    fn from(side: PositionSide) -> Self {
        match side {
            PositionSide::Top => Self::Top,
            PositionSide::Right => Self::Right,
            PositionSide::Bottom => Self::Bottom,
            PositionSide::Left => Self::Left,
        }
    }
}

/// How `position-area` aligns an element along the anchor's cross axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionAlignment {
    Start,
    Center,
    End,
}

impl From<PositionAlignment> for acacia_ui_api::UiPopupAlignment {
    fn from(alignment: PositionAlignment) -> Self {
        match alignment {
            PositionAlignment::Start => Self::Start,
            PositionAlignment::Center => Self::Center,
            PositionAlignment::End => Self::End,
        }
    }
}

/// CSS `position-area`: `<side> [center | span-left | span-right | span-top | span-bottom]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionArea {
    #[default]
    None,
    Area {
        side: PositionSide,
        alignment: PositionAlignment,
    },
}

/// CSS `position-try-fallbacks`: `none | [flip-block || flip-inline]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionTryFallbacks {
    pub flip_block: bool,
    pub flip_inline: bool,
}

impl PositionTryFallbacks {
    pub const NONE: Self = Self {
        flip_block: false,
        flip_inline: false,
    };
}

/// CSS `interest-delay-start` / `interest-delay-end`: `normal | <time [0,∞]>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum InterestDelay {
    #[default]
    Normal,
    Seconds(f32),
}
