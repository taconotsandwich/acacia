//! Stable identifiers for the canonical style longhands.
//!
//! Every canonical longhand owns one explicit [`UiPropertyId`]. The numbers are
//! written down here, never derived from declaration order, so inserting a
//! property adds one line and renumbers nothing. Identifiers are grouped into
//! reserved ranges by concern; each range keeps spare numbers so a new
//! longhand joins its own group without disturbing any other.
//!
//! Shorthands are absent on purpose. A shorthand is expanded into longhands
//! before the cascade sees it, so it has no identifier and can never be a
//! runtime mutation target.
//!
//! Some CSS shorthands are single longhands in this engine because it stores
//! exactly one computed value for them: `gap`, `overflow`, and `transition`
//! have no per-axis or per-part longhands to expand into.

use acacia_ui_api::UiPropertyId;

use super::CssProperty;

macro_rules! longhands {
    ( $( $konst:ident = $id:literal, $css:literal; )* ) => {
        $( pub const $konst: UiPropertyId = UiPropertyId::new($id); )*

        /// Every canonical longhand as `(stable id, CSS name)`, ordered by id.
        pub const LONGHANDS: &[(UiPropertyId, &str)] = &[ $( ($konst, $css), )* ];
    };
}

longhands! {
    // Box and stacking: 1-19.
    DISPLAY = 1, "display";
    POSITION = 2, "position";
    OVERFLOW = 3, "overflow";
    VISIBILITY = 4, "visibility";
    POINTER_EVENTS = 5, "pointer-events";
    CURSOR = 6, "cursor";
    Z_INDEX = 7, "z-index";

    // Flex: 20-39.
    FLEX_DIRECTION = 20, "flex-direction";
    FLEX_WRAP = 21, "flex-wrap";
    JUSTIFY_CONTENT = 22, "justify-content";
    ALIGN_ITEMS = 23, "align-items";
    ALIGN_SELF = 24, "align-self";
    FLEX_GROW = 25, "flex-grow";
    FLEX_SHRINK = 26, "flex-shrink";
    FLEX_BASIS = 27, "flex-basis";
    GAP = 28, "gap";

    // Grid: 40-59.
    GRID_TEMPLATE_COLUMNS = 40, "grid-template-columns";
    GRID_TEMPLATE_ROWS = 41, "grid-template-rows";
    GRID_COLUMN = 42, "grid-column";
    GRID_ROW = 43, "grid-row";

    // Sizing: 60-79.
    WIDTH = 60, "width";
    HEIGHT = 61, "height";
    MIN_WIDTH = 62, "min-width";
    MIN_HEIGHT = 63, "min-height";
    MAX_WIDTH = 64, "max-width";
    MAX_HEIGHT = 65, "max-height";

    // Inset: 80-89.
    TOP = 80, "top";
    RIGHT = 81, "right";
    BOTTOM = 82, "bottom";
    LEFT = 83, "left";

    // Margin: 90-99.
    MARGIN_TOP = 90, "margin-top";
    MARGIN_RIGHT = 91, "margin-right";
    MARGIN_BOTTOM = 92, "margin-bottom";
    MARGIN_LEFT = 93, "margin-left";

    // Padding: 100-109.
    PADDING_TOP = 100, "padding-top";
    PADDING_RIGHT = 101, "padding-right";
    PADDING_BOTTOM = 102, "padding-bottom";
    PADDING_LEFT = 103, "padding-left";

    // Border width: 110-119.
    BORDER_TOP_WIDTH = 110, "border-top-width";
    BORDER_RIGHT_WIDTH = 111, "border-right-width";
    BORDER_BOTTOM_WIDTH = 112, "border-bottom-width";
    BORDER_LEFT_WIDTH = 113, "border-left-width";

    // Border color: 120-129.
    BORDER_TOP_COLOR = 120, "border-top-color";
    BORDER_RIGHT_COLOR = 121, "border-right-color";
    BORDER_BOTTOM_COLOR = 122, "border-bottom-color";
    BORDER_LEFT_COLOR = 123, "border-left-color";

    // Border radius: 130-139.
    BORDER_TOP_LEFT_RADIUS = 130, "border-top-left-radius";
    BORDER_TOP_RIGHT_RADIUS = 131, "border-top-right-radius";
    BORDER_BOTTOM_RIGHT_RADIUS = 132, "border-bottom-right-radius";
    BORDER_BOTTOM_LEFT_RADIUS = 133, "border-bottom-left-radius";

    // Border image: 140-149.
    BORDER_IMAGE_SOURCE = 140, "border-image-source";
    BORDER_IMAGE_SLICE = 141, "border-image-slice";
    BORDER_IMAGE_WIDTH = 142, "border-image-width";
    BORDER_IMAGE_REPEAT = 143, "border-image-repeat";

    // Background: 150-169.
    BACKGROUND_COLOR = 150, "background-color";
    BACKGROUND_IMAGE = 151, "background-image";
    BACKGROUND_SIZE = 152, "background-size";
    BACKGROUND_POSITION = 153, "background-position";
    BACKGROUND_REPEAT = 154, "background-repeat";

    // Text and font: 170-189.
    COLOR = 170, "color";
    FONT_FAMILY = 171, "font-family";
    FONT_SIZE = 172, "font-size";
    FONT_WEIGHT = 173, "font-weight";
    LINE_HEIGHT = 174, "line-height";
    TEXT_ALIGN = 175, "text-align";

    // Effects and animation: 190-209.
    OPACITY = 190, "opacity";
    BOX_SHADOW = 191, "box-shadow";
    TRANSITION = 192, "transition";
}

/// The stable identifier of the canonical longhand named `css_name`.
///
/// Shorthand and unknown names have no identifier.
pub fn longhand_id(css_name: &str) -> Option<UiPropertyId> {
    LONGHANDS
        .iter()
        .find(|(_, name)| *name == css_name)
        .map(|(id, _)| *id)
}

/// The CSS name of the canonical longhand `id` identifies, or `None` when no
/// longhand carries that identifier.
pub fn longhand_css_name(id: UiPropertyId) -> Option<&'static str> {
    LONGHANDS
        .iter()
        .find(|(candidate, _)| *candidate == id)
        .map(|(_, name)| *name)
}

/// Whether `css_name` names a shorthand the parser expands into longhands.
///
/// A shorthand never reaches the cascade and never receives an identifier.
pub fn is_shorthand(css_name: &str) -> bool {
    crate::parser::shorthand::shorthand_expander(css_name).is_some()
}

/// Every shorthand the parser expands into longhands.
pub fn shorthand_css_names() -> impl Iterator<Item = &'static str> {
    crate::parser::shorthand::SHORTHANDS
        .iter()
        .map(|(name, _)| *name)
}

impl CssProperty {
    /// The stable identifier of this longhand.
    ///
    /// Every parsed declaration is a longhand, so every declaration has an
    /// identifier.
    pub fn id(&self) -> UiPropertyId {
        match self {
            Self::Display(_) => DISPLAY,
            Self::Position(_) => POSITION,
            Self::Overflow(_) => OVERFLOW,
            Self::Visibility(_) => VISIBILITY,
            Self::PointerEvents(_) => POINTER_EVENTS,
            Self::Cursor(_) => CURSOR,
            Self::ZIndex(_) => Z_INDEX,

            Self::FlexDirection(_) => FLEX_DIRECTION,
            Self::FlexWrap(_) => FLEX_WRAP,
            Self::JustifyContent(_) => JUSTIFY_CONTENT,
            Self::AlignItems(_) => ALIGN_ITEMS,
            Self::AlignSelf(_) => ALIGN_SELF,
            Self::FlexGrow(_) => FLEX_GROW,
            Self::FlexShrink(_) => FLEX_SHRINK,
            Self::FlexBasis(_) => FLEX_BASIS,
            Self::Gap(_) => GAP,

            Self::GridTemplateColumns(_) => GRID_TEMPLATE_COLUMNS,
            Self::GridTemplateRows(_) => GRID_TEMPLATE_ROWS,
            Self::GridColumn(_) => GRID_COLUMN,
            Self::GridRow(_) => GRID_ROW,

            Self::Width(_) => WIDTH,
            Self::Height(_) => HEIGHT,
            Self::MinWidth(_) => MIN_WIDTH,
            Self::MinHeight(_) => MIN_HEIGHT,
            Self::MaxWidth(_) => MAX_WIDTH,
            Self::MaxHeight(_) => MAX_HEIGHT,

            Self::Top(_) => TOP,
            Self::Right(_) => RIGHT,
            Self::Bottom(_) => BOTTOM,
            Self::Left(_) => LEFT,

            Self::MarginTop(_) => MARGIN_TOP,
            Self::MarginRight(_) => MARGIN_RIGHT,
            Self::MarginBottom(_) => MARGIN_BOTTOM,
            Self::MarginLeft(_) => MARGIN_LEFT,

            Self::PaddingTop(_) => PADDING_TOP,
            Self::PaddingRight(_) => PADDING_RIGHT,
            Self::PaddingBottom(_) => PADDING_BOTTOM,
            Self::PaddingLeft(_) => PADDING_LEFT,

            Self::BorderTopWidth(_) => BORDER_TOP_WIDTH,
            Self::BorderRightWidth(_) => BORDER_RIGHT_WIDTH,
            Self::BorderBottomWidth(_) => BORDER_BOTTOM_WIDTH,
            Self::BorderLeftWidth(_) => BORDER_LEFT_WIDTH,

            Self::BorderTopColor(_) => BORDER_TOP_COLOR,
            Self::BorderRightColor(_) => BORDER_RIGHT_COLOR,
            Self::BorderBottomColor(_) => BORDER_BOTTOM_COLOR,
            Self::BorderLeftColor(_) => BORDER_LEFT_COLOR,

            Self::BorderTopLeftRadius(_) => BORDER_TOP_LEFT_RADIUS,
            Self::BorderTopRightRadius(_) => BORDER_TOP_RIGHT_RADIUS,
            Self::BorderBottomRightRadius(_) => BORDER_BOTTOM_RIGHT_RADIUS,
            Self::BorderBottomLeftRadius(_) => BORDER_BOTTOM_LEFT_RADIUS,

            Self::BorderImageSource(_) => BORDER_IMAGE_SOURCE,
            Self::BorderImageSlice(_, _) => BORDER_IMAGE_SLICE,
            Self::BorderImageWidth(_) => BORDER_IMAGE_WIDTH,
            Self::BorderImageRepeat => BORDER_IMAGE_REPEAT,

            Self::BackgroundColor(_) => BACKGROUND_COLOR,
            Self::BackgroundImage(_) => BACKGROUND_IMAGE,
            Self::BackgroundSize(_) => BACKGROUND_SIZE,
            Self::BackgroundPosition(_) => BACKGROUND_POSITION,
            Self::BackgroundRepeat(_) => BACKGROUND_REPEAT,

            Self::Color(_) => COLOR,
            Self::FontFamily(_) => FONT_FAMILY,
            Self::FontSize(_) => FONT_SIZE,
            Self::FontWeight(_) => FONT_WEIGHT,
            Self::LineHeight(_) => LINE_HEIGHT,
            Self::TextAlign(_) => TEXT_ALIGN,

            Self::Opacity(_) => OPACITY,
            Self::BoxShadow(_) => BOX_SHADOW,
            Self::Transition(_) => TRANSITION,
        }
    }
}

#[cfg(test)]
#[path = "../tests/property/id.rs"]
mod tests;
