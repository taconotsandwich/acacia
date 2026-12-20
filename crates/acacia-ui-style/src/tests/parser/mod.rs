use super::*;
use crate::custom::CustomProperties;
use crate::units;
use acacia_text::{Direction, TextTransform, WhiteSpace};
use acacia_ui_api::{UIBackgroundRepeatStyle, UIFillRule, UIRadialGradientShape};

/// Parse one `name: value` inline declaration list, returning `Err` if dropped.
fn parse_decl_list(name: &str, value: &str) -> Result<Vec<Declaration>, Vec<CssDiagnostic>> {
    let (declarations, diagnostics) = parse_inline_style_with_diagnostics(&format!("{name}: {value}"));
    if diagnostics.is_empty() && !declarations.is_empty() {
        Ok(declarations)
    } else {
        Err(diagnostics)
    }
}

/// Every longhand the first rule of `css` declares, in cascade order.
fn properties(css: &str) -> Vec<CssProperty> {
    let sheet = parse_stylesheet(css).unwrap();
    sheet.rules[0]
        .declarations
        .iter()
        .map(|d| d.parsed().expect("authored CSS is read where it is written").clone())
        .collect()
}

fn single_property(css: &str) -> CssProperty {
    let mut props = properties(css);
    assert_eq!(props.len(), 1, "expected one longhand from {css:?}");
    props.remove(0)
}

/// The one longhand an inline `name: value` declaration writes.
fn inline_longhand(name: &str, value: &str) -> CssProperty {
    let declarations = parse_decl_list(name, value).expect("the grammar accepts this declaration");
    let [declaration] = declarations.as_slice() else {
        panic!("expected one longhand from `{name}: {value}`");
    };
    declaration
        .value
        .compute(&CustomProperties::default(), &units::Context::default())
        .expect("the value must be readable")
        .value
        .into_owned()
}

include!("values.rs");
include!("advanced.rs");
include!("grid_tracks.rs");
include!("gradient.rs");
include!("horizontal_features.rs");
include!("animation.rs");
include!("keyframes.rs");
include!("diagnostics.rs");
include!("shorthand.rs");
include!("outline.rs");
include!("scrollbar.rs");
include!("clip_path.rs");
include!("filter.rs");
include!("math.rs");
include!("media.rs");
include!("supports.rs");
include!("text_paint.rs");
