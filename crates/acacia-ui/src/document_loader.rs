use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_style::parse_stylesheet;

use crate::document::UIDocument;
use crate::html_parser::parse_html;

pub struct UIDocumentLoader;

impl AssetLoader for UIDocumentLoader {
    type Asset = UIDocument;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<UIDocument, AssetError> {
        let html = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;

        Ok(parse_ui_document(&html))
    }

    fn extensions(&self) -> &[&str] {
        &["html"]
    }
}

pub fn parse_ui_document(markup: &str) -> UIDocument {
    let dom = parse_html(markup);

    let mut stylesheets = Vec::new();
    extract_stylesheets(&dom, &mut stylesheets);

    let css_hrefs = extract_link_hrefs(&dom);

    UIDocument {
        dom,
        stylesheets,
        css_hrefs,
    }
}

fn extract_stylesheets(
    dom: &crate::dom::DomTree,
    stylesheets: &mut Vec<acacia_ui_style::Stylesheet>,
) {
    for node in &dom.nodes {
        if node.tag == "style" {
            if let Some(ref css_text) = node.text_content {
                if let Ok(sheet) = parse_stylesheet(css_text) {
                    stylesheets.push(sheet);
                }
            }
        }
    }
}

/// Collect `href` values from `<link rel="stylesheet" href="...">` elements.
fn extract_link_hrefs(dom: &crate::dom::DomTree) -> Vec<String> {
    let mut hrefs = Vec::new();
    for node in &dom.nodes {
        if node.tag != "link" {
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
mod tests {
    use super::parse_ui_document;

    #[test]
    fn parses_new_document_template_into_panel_with_controls() {
        // The same template the editor's "New UI Document" writes; it must parse
        // into a real DOM with the authored controls.
        let markup = "<html>\n  <body>\n    <panel class=\"root\">\n      <label text=\"New Document\"></label>\n      <button text=\"Click\"></button>\n    </panel>\n  </body>\n</html>\n";
        let document = parse_ui_document(markup);
        assert!(document.dom.nodes.iter().any(|node| node.tag == "panel"));
        assert!(document.dom.nodes.iter().any(|node| node.tag == "label"));
        assert!(document.dom.nodes.iter().any(|node| node.tag == "button"));
    }
}
