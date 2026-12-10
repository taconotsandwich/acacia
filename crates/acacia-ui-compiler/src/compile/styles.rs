//! Compiling authored CSS: inline `<style>` blocks, `style` attributes, and
//! the links to stylesheets that stay separate assets.

use acacia_ui_core::compiled::{
    CompiledDeclaration, CompiledFontFace, CompiledKeyframeBlock, CompiledKeyframes, CompiledStyleRule,
};
use acacia_ui_style::{
    CssDiagnostic, parse_inline_style_with_diagnostics, parse_stylesheet_with_diagnostics, rebase_css_urls,
};

use crate::compile::DocumentBuilder;
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceRange};

impl DocumentBuilder<'_> {
    /// Compile every `<style>` block in the document and record every linked
    /// stylesheet.
    pub(crate) fn compile_styles(&mut self, source: &UiSourceDocument) {
        for index in source.elements_by_tag("style").collect::<Vec<_>>() {
            let range = source.range(index).unwrap_or_default();
            let Some(css) = source.direct_text(index) else {
                continue;
            };
            let (stylesheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
            self.report_css(&diagnostics, range);
            for rule in &stylesheet.rules {
                for selector in &rule.selectors {
                    let order = self.rules.len() as u32;
                    self.rules.push(CompiledStyleRule {
                        selector: selector.clone(),
                        order,
                        condition: rule.condition.clone(),
                        containers: rule.containers.clone(),
                        declarations: rule.declarations.clone(),
                    });
                }
            }
            for rule in &stylesheet.keyframes {
                let name = self.strings.intern(&rule.name);
                self.keyframes.push(CompiledKeyframes {
                    name,
                    blocks: rule
                        .blocks
                        .iter()
                        .map(|block| CompiledKeyframeBlock {
                            offsets: block.offsets.clone(),
                            declarations: block.declarations.clone(),
                        })
                        .collect(),
                });
            }
            for face in &stylesheet.font_faces {
                let rebased = self.resource_href(&face.src, range);
                let family = self.strings.intern(&face.family);
                let src = self.strings.intern(&rebased);
                self.font_faces.push(CompiledFontFace {
                    family,
                    src,
                    weight: face.weight,
                    style: face.style,
                });
            }
        }
        for index in source.elements_by_tag("link") {
            if !source
                .attribute(index, "rel")
                .is_some_and(|rel| rel.eq_ignore_ascii_case("stylesheet"))
            {
                continue;
            }
            let Some(href) = source
                .attribute(index, "href")
                .map(str::trim)
                .filter(|href| !href.is_empty())
            else {
                continue;
            };
            let href = self.resource_href(href, source.range(index).unwrap_or_default());
            let href = self.strings.intern(&href);
            self.links.push(href);
        }
    }

    /// Compile one `style` attribute, rebasing relative `url()` targets from
    /// imported component documents against the entry document.
    pub(crate) fn compile_inline_style(&mut self, style: &str, range: UiSourceRange) -> Vec<CompiledDeclaration> {
        let rebased;
        let style = if range.document != 0 {
            rebased = rebase_css_urls(style, |href| self.resource_href(href, range));
            rebased.as_str()
        } else {
            style
        };
        let (declarations, diagnostics) = parse_inline_style_with_diagnostics(style);
        for diagnostic in &diagnostics {
            self.error(
                range,
                UiCompileErrorKind::DroppedCss {
                    diagnostic: diagnostic.clone(),
                },
            );
        }
        declarations
    }

    /// Report what the style parser dropped, on the authored line it was on.
    fn report_css(&mut self, diagnostics: &[CssDiagnostic], block: UiSourceRange) {
        for diagnostic in diagnostics {
            let line = block.start.saturating_add(diagnostic.location.line.saturating_sub(1));
            self.error(
                UiSourceRange::line(line).in_document(block.document),
                UiCompileErrorKind::DroppedCss {
                    diagnostic: diagnostic.clone(),
                },
            );
        }
    }

    pub(crate) fn resource_href(&self, href: &str, range: UiSourceRange) -> String {
        if range.document == 0 {
            return href.to_owned();
        }
        crate::source::resources::rebase_href(
            std::path::Path::new(&self.documents[0]),
            std::path::Path::new(&self.documents[range.document as usize]),
            href,
        )
    }
}
