//! Engine-internal constructors and accessors excluded from `script`.

use acacia_ui_style::Stylesheet;

use crate::CascadingStyleSheets;

/// Construct a [`CascadingStyleSheets`] asset from a parsed [`Stylesheet`].
pub fn cascading_style_sheets(stylesheet: Stylesheet) -> CascadingStyleSheets {
    CascadingStyleSheets { stylesheet }
}

/// Borrow the parsed [`Stylesheet`] inside `asset`.
pub fn stylesheet(asset: &CascadingStyleSheets) -> &Stylesheet {
    &asset.stylesheet
}
