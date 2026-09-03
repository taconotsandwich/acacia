//! Compiling authored CSS: inline `<style>` blocks, `style` attributes, and
//! the links to stylesheets that stay separate assets.

use acacia_ui_core::compiled::{
    CompiledDeclaration, CompiledKeyframeBlock, CompiledKeyframes, CompiledStyleRule,
};
use acacia_ui_style::{
    parse_inline_style_with_diagnostics, parse_stylesheet_with_diagnostics, CssDiagnostic,
};

use crate::compile::DocumentBuilder;
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceRange};

impl DocumentBuilder<'_> {
    /// Compile every `<style>` block in the document and record every linked
    /// stylesheet.
    pub(crate) fn compile_styles(&mut self, source: &UiSourceDocument) {
        for index in source.elements_by_tag("style").collect::<Vec<_>>() {
            let line = source.node(index).map_or(0, |node| node.line);
            let Some(css) = source.direct_text(index) else {
                continue;
            };
            let (stylesheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
            self.report_css(&diagnostics, line);
            for rule in &stylesheet.rules {
                // A rule's conditions are the same however many selectors it
                // carries, so each is written once and every selector of the
                // rule names the same string.
                let condition = rule
                    .condition
                    .as_ref()
                    .map(|condition| self.strings.intern(&condition.to_string()));
                let containers: Vec<_> = rule
                    .containers
                    .iter()
                    .map(|container| self.strings.intern(&container.to_string()))
                    .collect();
                for selector in rule.canonical_selectors() {
                    let order = self.rules.len() as u32;
                    let text = self.strings.intern(&selector.text);
                    self.rules.push(CompiledStyleRule {
                        selector: text,
                        specificity: selector.specificity,
                        order,
                        condition,
                        containers: containers.clone(),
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
        }
        for href in source.stylesheet_links() {
            let href = self.strings.intern(href);
            self.links.push(href);
        }
    }

    /// Compile one `style` attribute.
    pub(crate) fn compile_inline_style(
        &mut self,
        style: &str,
        range: UiSourceRange,
    ) -> Vec<CompiledDeclaration> {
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
    fn report_css(&mut self, diagnostics: &[CssDiagnostic], block_line: u32) {
        for diagnostic in diagnostics {
            let line = block_line.saturating_add(diagnostic.location.line.saturating_sub(1));
            self.error(
                UiSourceRange::line(line),
                UiCompileErrorKind::DroppedCss {
                    diagnostic: diagnostic.clone(),
                },
            );
        }
    }
}
