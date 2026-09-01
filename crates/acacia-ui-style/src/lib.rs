pub mod cascade;
pub mod computed;
pub mod parser;
pub mod property;
pub mod pseudo;
pub mod selector;

pub use acacia_ui_api::UiPropertyId;
pub use cascade::StyleResolver;
pub use computed::ComputedStyle;
pub use parser::{
    parse_inline_declaration, parse_inline_style, parse_inline_style_with_diagnostics,
    parse_stylesheet, parse_stylesheet_with_diagnostics, CssDiagnostic, CssDropReason, CssLocation,
    Declaration, StyleParseError, StyleRule, Stylesheet,
};
pub use property::id::{
    is_shorthand, longhand_css_name, longhand_id, shorthand_css_names, LONGHANDS,
};
pub use property::{
    AlignItems, BackgroundPosition, BackgroundPositionAxis, BackgroundRepeat,
    BackgroundRepeatStyle, BackgroundSize, BackgroundSizeValue, BorderImage, BorderImageSliceValue,
    BorderImageWidthValue, BoxShadow, Color, Corners, CssProperty, Cursor, Display, FlexDirection,
    FlexWrap, GridLine, JustifyContent, LengthPercentage, LengthPercentageAuto, LineHeight,
    Overflow, PointerEvents, Position, Sides, TextAlign, TimingFunction, TrackSize, Transition,
    Visibility, ZIndex,
};
pub use pseudo::PseudoState;
pub use selector::{match_selector_text, DomAccess, SelectorMatch, SelectorMatchError};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
