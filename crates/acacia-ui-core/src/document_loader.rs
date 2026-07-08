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
    let parsed_dom = parse_html(markup);

    let mut stylesheets = Vec::new();
    extract_stylesheets(&parsed_dom, &mut stylesheets);

    let css_hrefs = extract_link_hrefs(&parsed_dom);
    let dom = runtime_dom_from_body(parsed_dom);

    UIDocument {
        dom,
        stylesheets,
        css_hrefs,
    }
}

fn runtime_dom_from_body(dom: crate::dom::DomTree) -> crate::dom::DomTree {
    let Some(body_index) = dom.nodes.iter().position(|node| node.tag == "body") else {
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

    #[test]
    fn parses_runtime_document_from_body_subtree() {
        let markup = concat!(
            "<!doctype html><html><head>",
            "<style>.panel { width: 100px; }</style>",
            "<link rel=\"stylesheet\" href=\"theme.css\">",
            "</head><body id=\"root\"><div id=\"main\">Play</div></body></html>"
        );
        let document = parse_ui_document(markup);

        assert_eq!(document.dom.root, 0);
        assert_eq!(document.dom.node(0).tag, "body");
        assert_eq!(document.dom.node(0).id.as_deref(), Some("root"));
        assert!(document.dom.query_selector("#main").is_some());
        assert!(document
            .dom
            .nodes
            .iter()
            .all(|node| node.tag != "head" && node.tag != "style" && node.tag != "link"));
        assert_eq!(document.stylesheets.len(), 1);
        assert_eq!(document.css_hrefs, vec!["theme.css".to_string()]);
    }
}
