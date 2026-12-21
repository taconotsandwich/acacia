//! Compiling authored CSS: inline `<style>` blocks, `style` attributes, and
//! `<link rel="stylesheet">` entries on the document root in exact tree order.

use acacia_ui_core::node_document::UIStyleEntry;
use acacia_ui_style::{
    CssDiagnostic, Declaration, parse_inline_style_with_diagnostics, parse_stylesheet_with_diagnostics, rebase_css_urls,
};

use crate::compile::DocumentBuilder;
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceRange};

impl DocumentBuilder<'_> {
    pub(crate) fn compile_styles(&mut self, source: &UISourceDocument) {
        self.compile_document_styles(source, 0);
    }

    fn compile_document_styles(&mut self, source: &UISourceDocument, document: u32) {
        for (index, node) in source.nodes().iter().enumerate() {
            let index = index as u32;
            if node.document != document {
                continue;
            }
            let Some(element) = node.element() else {
                continue;
            };
            match element.tag.as_str() {
                "style" => self.compile_style_block(source, index),
                "link" => match source.imports.iter().find(|(link, _)| *link == index) {
                    Some(&(_, imported)) => self.compile_document_styles(source, imported),
                    None if element
                        .attribute("rel")
                        .is_some_and(|rel| rel.eq_ignore_ascii_case("stylesheet")) =>
                    {
                        self.link_stylesheet(source, index);
                    }
                    None => {}
                },
                _ => {}
            }
        }
    }

    fn compile_style_block(&mut self, source: &UISourceDocument, index: u32) {
        let range = source.range(index).unwrap_or_default();
        let Some(css) = source.direct_text(index) else {
            return;
        };
        let css = if range.document != 0 {
            rebase_css_urls(&css, |href| self.resource_href(href, range))
        } else {
            css
        };
        let (_stylesheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        self.report_css(&diagnostics, range);
        self.styles.push(UIStyleEntry::Inline(css));
    }

    fn link_stylesheet(&mut self, source: &UISourceDocument, index: u32) {
        let Some(href) = source
            .attribute(index, "href")
            .map(str::trim)
            .filter(|href| !href.is_empty())
        else {
            return;
        };
        let href = self.resource_href(href, source.range(index).unwrap_or_default());
        self.styles.push(UIStyleEntry::Link(href));
    }

    pub(crate) fn compile_inline_style(
        &mut self,
        style: &str,
        range: UISourceRange,
    ) -> (Option<String>, Vec<Declaration>) {
        let rebased = if range.document != 0 {
            rebase_css_urls(style, |href| self.resource_href(href, range))
        } else {
            style.to_owned()
        };
        let (declarations, diagnostics) = parse_inline_style_with_diagnostics(&rebased);
        for diagnostic in &diagnostics {
            self.error(
                range,
                UICompileErrorKind::DroppedCss {
                    diagnostic: diagnostic.clone(),
                },
            );
        }
        let css = (!rebased.trim().is_empty()).then_some(rebased);
        (css, declarations)
    }

    fn report_css(&mut self, diagnostics: &[CssDiagnostic], block: UISourceRange) {
        for diagnostic in diagnostics {
            let line = block.start.saturating_add(diagnostic.location.line.saturating_sub(1));
            self.error(
                UISourceRange::line(line).in_document(block.document),
                UICompileErrorKind::DroppedCss {
                    diagnostic: diagnostic.clone(),
                },
            );
        }
    }

    pub(crate) fn resource_href(&self, href: &str, range: UISourceRange) -> String {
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
