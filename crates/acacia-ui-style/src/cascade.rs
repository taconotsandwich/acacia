use std::sync::LazyLock;

use selectors::context::SelectorCaches;

use crate::computed::ComputedStyle;
use crate::parser::{parse_inline_declaration, parse_inline_style, Stylesheet};
use crate::property::*;
use crate::selector::{selector_specificity_if_matches, DomAccess, UiElement};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CascadeOrigin {
    UserAgent = 0,
    Author = 1,
}

const UA_CSS: &str = r#"
html, body, div, section, article, nav, aside, header, footer, main { display: block; }
head, style, script, link, meta, title { display: none; }
body { margin: 8px; }
"#;

static UA_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_CSS).expect("UA stylesheet must parse"));

pub struct StyleResolver;

struct MatchedDeclaration<'a> {
    property: CssProperty,
    important: bool,
    specificity: u32,
    source_order: usize,
    origin: CascadeOrigin,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl StyleResolver {
    pub fn resolve(
        dom: &dyn DomAccess,
        node_index: u32,
        parent_style: Option<&ComputedStyle>,
        stylesheets: &[Stylesheet],
    ) -> ComputedStyle {
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        let element = UiElement {
            dom,
            index: node_index,
        };

        let mut caches = SelectorCaches::default();

        // Collect UA stylesheet matches first.
        Self::collect_matches(
            &UA_STYLESHEET,
            CascadeOrigin::UserAgent,
            &element,
            &mut caches,
            &mut matched,
            &mut order,
        );

        // Then collect author stylesheet matches.
        for stylesheet in stylesheets {
            Self::collect_matches(
                stylesheet,
                CascadeOrigin::Author,
                &element,
                &mut caches,
                &mut matched,
                &mut order,
            );
        }

        if let Some(style) = dom.inline_style(node_index) {
            for decl in parse_inline_style(style) {
                matched.push(MatchedDeclaration {
                    property: decl.property,
                    important: decl.important,
                    specificity: u32::MAX,
                    source_order: order,
                    origin: CascadeOrigin::Author,
                    _marker: std::marker::PhantomData,
                });
                order += 1;
            }
        }

        for (property, value) in dom.inline_style_properties(node_index) {
            if value.trim().is_empty() {
                continue;
            }
            for decl in parse_inline_declaration(&property, &value) {
                matched.push(MatchedDeclaration {
                    property: decl.property,
                    important: decl.important,
                    specificity: u32::MAX,
                    source_order: order,
                    origin: CascadeOrigin::Author,
                    _marker: std::marker::PhantomData,
                });
                order += 1;
            }
        }

        matched.sort_by(|a, b| {
            let a_imp = a.important as u8;
            let b_imp = b.important as u8;
            a_imp
                .cmp(&b_imp)
                .then_with(|| a.origin.cmp(&b.origin))
                .then_with(|| a.specificity.cmp(&b.specificity))
                .then_with(|| a.source_order.cmp(&b.source_order))
        });

        let mut style = parent_style
            .map(ComputedStyle::inherited_from)
            .unwrap_or_default();

        for m in &matched {
            registry::apply(&mut style, &m.property);
        }

        style
    }

    fn collect_matches<'a>(
        stylesheet: &'a Stylesheet,
        origin: CascadeOrigin,
        element: &UiElement<'_>,
        caches: &mut SelectorCaches,
        matched: &mut Vec<MatchedDeclaration<'a>>,
        order: &mut usize,
    ) {
        for rule in &stylesheet.rules {
            for selector in rule.selectors.slice() {
                if let Some(spec) = selector_specificity_if_matches(selector, element, caches) {
                    for decl in &rule.declarations {
                        matched.push(MatchedDeclaration {
                            property: decl.property.clone(),
                            important: decl.important,
                            specificity: spec,
                            source_order: *order,
                            origin,
                            _marker: std::marker::PhantomData,
                        });
                        *order += 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/cascade/mod.rs"]
mod tests;
