//! Compiling authored CSS: inline `<style>` blocks, `style` attributes, and
//! the links to stylesheets that stay separate assets, each at its place in
//! the cascade.

use acacia_ui_core::compiled::{
    CompiledFontFace, CompiledKeyframeBlock, CompiledKeyframes, CompiledStyleRule, CompiledStylesheetLink,
};
use acacia_ui_style::{
    CssDiagnostic, Declaration, parse_inline_style_with_diagnostics, parse_stylesheet_with_diagnostics, rebase_css_urls,
};

use crate::compile::DocumentBuilder;
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceRange};

impl DocumentBuilder<'_> {
    /// Compile every `<style>` block and record every linked stylesheet, in
    /// cascade order.
    pub(crate) fn compile_styles(&mut self, source: &UISourceDocument) {
        self.compile_document_styles(source, 0);
    }

    /// Compile the styles of `document` in tree order. An imported file's
    /// styles are compiled where its `<link rel="acacia-component">` is
    /// written, as HTML Imports apply an imported document's styles, so a
    /// later style outranks an earlier one wherever each was authored.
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

    /// Compile one `<style>` block's rules, `@keyframes` and `@font-face`.
    fn compile_style_block(&mut self, source: &UISourceDocument, index: u32) {
        let range = source.range(index).unwrap_or_default();
        let Some(css) = source.direct_text(index) else {
            return;
        };
        let (stylesheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        self.report_css(&diagnostics, range);
        let anon_base = self.next_anonymous_layer;
        let mut max_anon = 0u32;
        let remap_layer = |layer: &[acacia_ui_style::LayerSegment], max_anon: &mut u32| {
            layer
                .iter()
                .map(|seg| match seg {
                    acacia_ui_style::LayerSegment::Named(name) => acacia_ui_style::LayerSegment::Named(name.clone()),
                    acacia_ui_style::LayerSegment::Anonymous(id) => {
                        let shifted = id.saturating_add(1);
                        if shifted > *max_anon {
                            *max_anon = shifted;
                        }
                        acacia_ui_style::LayerSegment::Anonymous(anon_base.saturating_add(*id))
                    }
                })
                .collect()
        };
        for decl in &stylesheet.layer_order {
            self.layer_order.push(acacia_ui_style::LayerDeclaration {
                path: remap_layer(&decl.path, &mut max_anon),
                condition: decl.condition.clone(),
            });
        }
        for rule in &stylesheet.rules {
            let layer = remap_layer(&rule.layer, &mut max_anon);
            for selector in &rule.selectors {
                let order = self.rules.len() as u32;
                self.rules.push(CompiledStyleRule {
                    selector: selector.clone(),
                    order,
                    condition: rule.condition.clone(),
                    containers: rule.containers.clone(),
                    layer: layer.clone(),
                    declarations: rule.declarations.clone(),
                });
            }
        }
        self.next_anonymous_layer = self.next_anonymous_layer.saturating_add(max_anon);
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

    /// Record one `<link rel="stylesheet">` at its place after the inline
    /// styles compiled so far.
    fn link_stylesheet(&mut self, source: &UISourceDocument, index: u32) {
        let Some(href) = source
            .attribute(index, "href")
            .map(str::trim)
            .filter(|href| !href.is_empty())
        else {
            return;
        };
        let href = self.resource_href(href, source.range(index).unwrap_or_default());
        let href = self.strings.intern(&href);
        self.links.push(CompiledStylesheetLink {
            href,
            rules: self.rules.len() as u32,
            keyframes: self.keyframes.len() as u32,
            font_faces: self.font_faces.len() as u32,
            layers: self.layer_order.len() as u32,
        });
    }

    /// Compile one `style` attribute, rebasing relative `url()` targets from
    /// imported component documents against the entry document.
    pub(crate) fn compile_inline_style(&mut self, style: &str, range: UISourceRange) -> Vec<Declaration> {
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
                UICompileErrorKind::DroppedCss {
                    diagnostic: diagnostic.clone(),
                },
            );
        }
        declarations
    }

    /// Report what the style parser dropped, on the authored line it was on.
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
