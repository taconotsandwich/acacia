//! The authored source tree, projected into the runtime's current document.
//!
//! The runtime still mounts `UIDocument`, the mutable DOM the old loader
//! built. This module is the bridge from the one parser to that document, and
//! nothing more: it adds no parsing of its own, and it goes away with
//! `UIDocument` when the runtime mounts compiled documents.

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_core::document::UIDocument;
use acacia_ui_core::dom::{DomNode, DomTree};
use acacia_ui_style::{parse_stylesheet_with_diagnostics, CssDiagnostic};

use crate::source::{parse_ui_source, UiSourceDocument, UiSourceNodeKind};

/// Loads `.html` documents into the runtime's DOM.
pub struct UIDocumentLoader;

impl AssetLoader for UIDocumentLoader {
    type Asset = UIDocument;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<UIDocument, AssetError> {
        let html = String::from_utf8(bytes.to_vec())
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let (document, diagnostics) = parse_ui_document_with_diagnostics(&html);
        // Surface CSS the runtime dropped from inline `<style>` blocks so
        // authors are not left staring at a silently-ignored rule. External
        // `.css` files are diagnosed separately by `CssLoader`. The asset id
        // names the `.html` document the inline styles live in.
        for diagnostic in &diagnostics {
            tracing::warn!(
                target: "acacia_ui::css",
                asset = %ctx.asset_id,
                "dropped CSS in inline <style>: {diagnostic}"
            );
        }
        Ok(document)
    }

    fn extensions(&self) -> &[&str] {
        &["html"]
    }
}

/// Parse `html` into the runtime's DOM, as authored.
pub fn parse_html(html: &str) -> DomTree {
    runtime_dom(&parse_ui_source(html))
}

/// Parse a UI document for the runtime.
pub fn parse_ui_document(markup: &str) -> UIDocument {
    parse_ui_document_with_diagnostics(markup).0
}

/// Parse a UI document, also returning an author-facing diagnostic for every
/// CSS rule or declaration the style parser dropped from an inline `<style>`
/// block.
///
/// The returned [`UIDocument`] is identical to what [`parse_ui_document`]
/// produces - diagnostics are purely additive and never change which rules
/// apply. External `.css` files referenced by `<link>` are parsed (and
/// diagnosed) separately by the `CssLoader`.
pub fn parse_ui_document_with_diagnostics(markup: &str) -> (UIDocument, Vec<CssDiagnostic>) {
    let source = parse_ui_source(markup);
    let mut stylesheets = Vec::new();
    let mut diagnostics = Vec::new();
    for index in source.elements_by_tag("style") {
        let Some(css) = source.direct_text(index) else {
            continue;
        };
        let (stylesheet, mut dropped) = parse_stylesheet_with_diagnostics(&css);
        stylesheets.push(stylesheet);
        diagnostics.append(&mut dropped);
    }
    let css_hrefs = source
        .stylesheet_links()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let dom = body_subtree(&source, runtime_dom(&source));

    (
        UIDocument {
            dom,
            stylesheets,
            css_hrefs,
        },
        diagnostics,
    )
}

/// The authored tree as runtime DOM nodes, index for index.
fn runtime_dom(source: &UiSourceDocument) -> DomTree {
    let nodes = source
        .nodes()
        .iter()
        .map(|node| {
            let mut dom = match &node.kind {
                UiSourceNodeKind::Text(text) => DomNode::new_text(text.clone()),
                UiSourceNodeKind::Element(element) => {
                    let mut dom = DomNode::new(&element.tag);
                    for (name, value) in &element.attributes {
                        if name == "id" {
                            dom.id = Some(value.clone());
                        } else if name == "class" {
                            dom.classes = value.split_whitespace().map(str::to_owned).collect();
                        }
                        dom.attributes.push((name.clone(), value.clone()));
                    }
                    dom
                }
            };
            dom.parent = node.parent;
            dom.children = node.children.clone();
            dom
        })
        .collect();
    DomTree { nodes, root: 0 }
}

/// The runtime document is the `<body>` subtree: the head, its styles, and its
/// links are consumed while parsing, not mounted.
fn body_subtree(source: &UiSourceDocument, dom: DomTree) -> DomTree {
    let body = source.body();
    if body == source.root() {
        return dom;
    }
    let mut nodes = Vec::new();
    clone_subtree(&dom, body, None, &mut nodes);
    DomTree { nodes, root: 0 }
}

fn clone_subtree(
    source: &DomTree,
    index: u32,
    parent: Option<u32>,
    nodes: &mut Vec<DomNode>,
) -> u32 {
    let cloned = nodes.len() as u32;
    let mut node = source.nodes[index as usize].clone();
    node.parent = parent;
    node.children.clear();
    node.taffy_node = None;
    nodes.push(node);

    for child in &source.nodes[index as usize].children {
        let child = clone_subtree(source, *child, Some(cloned), nodes);
        nodes[cloned as usize].children.push(child);
    }
    cloned
}

#[cfg(test)]
#[path = "tests/runtime_document/mod.rs"]
mod tests;
