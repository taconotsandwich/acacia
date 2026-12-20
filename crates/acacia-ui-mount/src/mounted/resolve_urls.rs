//! Relative URLs resolved the way a browser resolves them: a `url()` in a
//! stylesheet against that stylesheet, and an `img`, `video` or `source`
//! `src` or `poster`, a `<style>` block and a `style` attribute against the
//! page. A leading `/`, a scheme and a binding are left to mean what they mean.

use acacia_ui_style::keyframes::{KeyframeBlock, KeyframesRule};
use acacia_ui_style::{Declaration, StyleRule, Stylesheet, parse_inline_style_with_diagnostics, rebase_css_urls};

use crate::systems::canvas_sync::resolve_css_href;

/// The key a document is mounted from, when it names a file that relative
/// URLs can be joined onto. A key that names an asset by identity has no
/// directory to join them to.
pub(crate) fn base_of(key: Option<&str>) -> Option<&str> {
    key.filter(|key| !key.is_empty() && !key.starts_with("asset:"))
}

/// An attribute that holds a URL the document loads.
pub(crate) fn is_resource_attribute(tag: &str, name: &str) -> bool {
    matches!(tag, "img" | "video" | "source") && matches!(name, "src" | "poster")
}

/// `url` resolved against `base`, or `url` itself when it escapes the asset
/// root.
pub(crate) fn resolve(base: &str, url: &str) -> String {
    resolve_css_href(base, url).unwrap_or_else(|| url.to_owned())
}

/// Resolve every relative `url()` the declarations hold against `base`.
pub(crate) fn resolve_declarations(declarations: &mut [Declaration], base: &str) {
    for declaration in declarations {
        if let Some(resolved) = resolved_declaration(declaration, base) {
            *declaration = resolved;
        }
    }
}

/// `declaration` with its `url()` values resolved, or `None` when none of them
/// changes.
///
/// The declaration is read again from the resolved text under the name it was
/// written under, so a shorthand's longhands each take their part of it.
fn resolved_declaration(declaration: &Declaration, base: &str) -> Option<Declaration> {
    let css = declaration.value.css();
    if !css.to_ascii_lowercase().contains("url(") {
        return None;
    }
    let resolved = rebase_css_urls(css, |url| resolve(base, url));
    if resolved == css {
        return None;
    }
    let text = format!(
        "{}: {}{}",
        declaration.value.written_as(),
        resolved,
        if declaration.important { " !important" } else { "" }
    );
    let (read, _) = parse_inline_style_with_diagnostics(&text);
    read.into_iter()
        .find(|candidate| candidate.target() == declaration.target())
}

/// `sheet` with every relative `url()` in its rules and `@keyframes` resolved
/// against `base`.
pub(crate) fn resolve_stylesheet(sheet: &Stylesheet, base: &str) -> Stylesheet {
    let rules: Vec<StyleRule> = sheet
        .rules
        .iter()
        .map(|rule| {
            let mut rule = rule.clone();
            resolve_declarations(&mut rule.declarations, base);
            rule
        })
        .collect();
    Stylesheet {
        rules: rules.into(),
        keyframes: sheet
            .keyframes
            .iter()
            .map(|rule| KeyframesRule {
                name: rule.name.clone(),
                blocks: rule
                    .blocks
                    .iter()
                    .map(|block| {
                        let mut declarations = block.declarations.clone();
                        resolve_declarations(&mut declarations, base);
                        KeyframeBlock {
                            offsets: block.offsets.clone(),
                            declarations,
                        }
                    })
                    .collect(),
            })
            .collect(),
        font_faces: sheet.font_faces.clone(),
        layer_order: sheet.layer_order.clone(),
    }
}
