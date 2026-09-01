use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_style::{parse_stylesheet_with_diagnostics, CssDiagnostic};

use crate::document::UIDocument;
use crate::html_parser::parse_html;

pub struct UIDocumentLoader;

impl AssetLoader for UIDocumentLoader {
    type Asset = UIDocument;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<UIDocument, AssetError> {
        let html = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;

        let (document, diagnostics) = parse_ui_document_with_diagnostics(&html);
        // Surface CSS the runtime dropped from inline `<style>` blocks so authors
        // are not left staring at a silently-ignored rule. External `.css` files
        // are diagnosed separately by `CssLoader`. The asset id names the `.html`
        // document the inline styles live in.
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

pub fn parse_ui_document(markup: &str) -> UIDocument {
    parse_ui_document_with_diagnostics(markup).0
}

/// Parse a UI document, also returning an author-facing diagnostic for every
/// CSS rule or declaration the runtime dropped from an inline `<style>` block.
///
/// The returned [`UIDocument`] is identical to what [`parse_ui_document`]
/// produces — diagnostics are purely additive and never change which rules
/// apply. External `.css` files referenced by `<link>` are parsed (and
/// diagnosed) separately by the `CssLoader`.
pub fn parse_ui_document_with_diagnostics(markup: &str) -> (UIDocument, Vec<CssDiagnostic>) {
    let parsed_dom = parse_html(markup);

    let mut stylesheets = Vec::new();
    let mut diagnostics = Vec::new();
    extract_stylesheets(&parsed_dom, &mut stylesheets, &mut diagnostics);

    let css_hrefs = extract_link_hrefs(&parsed_dom);
    let dom = runtime_dom_from_body(parsed_dom);

    (
        UIDocument {
            dom,
            stylesheets,
            css_hrefs,
        },
        diagnostics,
    )
}

fn runtime_dom_from_body(dom: crate::dom::DomTree) -> crate::dom::DomTree {
    let Some(body_index) = dom
        .nodes
        .iter()
        .position(|node| node.is_element() && node.tag == "body")
    else {
        return dom;
    };

    clone_subtree_as_document(&dom, body_index as u32)
}

fn clone_subtree_as_document(source: &crate::dom::DomTree, root_index: u32) -> crate::dom::DomTree {
    fn clone_node(
        source: &crate::dom::DomTree,
        old_index: u32,
        parent: Option<u32>,
        nodes: &mut Vec<crate::dom::DomNode>,
    ) -> u32 {
        let new_index = nodes.len() as u32;
        let mut node = source.nodes[old_index as usize].clone();
        node.parent = parent;
        node.children.clear();
        node.taffy_node = None;
        nodes.push(node);

        for &old_child in &source.nodes[old_index as usize].children {
            let new_child = clone_node(source, old_child, Some(new_index), nodes);
            nodes[new_index as usize].children.push(new_child);
        }

        new_index
    }

    let mut nodes = Vec::new();
    clone_node(source, root_index, None, &mut nodes);
    crate::dom::DomTree { nodes, root: 0 }
}

fn extract_stylesheets(
    dom: &crate::dom::DomTree,
    stylesheets: &mut Vec<acacia_ui_style::Stylesheet>,
    diagnostics: &mut Vec<CssDiagnostic>,
) {
    for (index, node) in dom.nodes.iter().enumerate() {
        if node.is_element() && node.tag == "style" {
            if let Some(css_text) = dom.direct_text_content(index as u32) {
                let (sheet, mut diags) = parse_stylesheet_with_diagnostics(&css_text);
                stylesheets.push(sheet);
                diagnostics.append(&mut diags);
            }
        }
    }
}

/// Collect `href` values from `<link rel="stylesheet" href="...">` elements.
fn extract_link_hrefs(dom: &crate::dom::DomTree) -> Vec<String> {
    let mut hrefs = Vec::new();
    for node in &dom.nodes {
        if !node.is_element() || node.tag != "link" {
            continue;
        }
        let is_stylesheet = node
            .attributes
            .iter()
            .any(|(k, v)| k == "rel" && v == "stylesheet");
        if !is_stylesheet {
            continue;
        }
        if let Some((_, href)) = node.attributes.iter().find(|(k, _)| k == "href") {
            if !href.is_empty() {
                hrefs.push(href.clone());
            }
        }
    }
    hrefs
}

#[cfg(test)]
#[path = "tests/document_loader/mod.rs"]
mod tests;
