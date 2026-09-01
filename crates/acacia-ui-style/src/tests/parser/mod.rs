use super::*;

/// Every longhand the first rule of `css` declares, in cascade order.
fn properties(css: &str) -> Vec<CssProperty> {
    let sheet = parse_stylesheet(css).unwrap();
    sheet.rules[0]
        .declarations
        .iter()
        .map(|d| d.property.clone())
        .collect()
}

fn single_property(css: &str) -> CssProperty {
    let mut props = properties(css);
    assert_eq!(props.len(), 1, "expected one longhand from {css:?}");
    props.remove(0)
}

/// The one longhand a `name: value` runtime declaration parses into.
fn inline_longhand(name: &str, value: &str) -> CssProperty {
    let mut declarations = parse_inline_declaration(name, value);
    assert_eq!(
        declarations.len(),
        1,
        "expected one longhand from `{name}: {value}`"
    );
    declarations.remove(0).property
}

include!("values.rs");
include!("advanced.rs");
include!("diagnostics.rs");
include!("shorthand.rs");
