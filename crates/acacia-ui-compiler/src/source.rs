//! The authored source tree: what the markup says, and nothing else.
//!
//! This is the only HTML parse in the engine. It produces authored facts -
//! tags, attributes, text, and the line each came from - with no runtime state
//! attached, so the same tree serves compilation, diagnostics, and the editor.

mod sink;

use crate::source::sink::parse_source;

/// One authored document, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct UiSourceDocument {
    nodes: Vec<UiSourceNode>,
    root: u32,
}

impl UiSourceDocument {
    /// Every node, in document order.
    pub fn nodes(&self) -> &[UiSourceNode] {
        &self.nodes
    }

    /// The node at `index`.
    pub fn node(&self, index: u32) -> Option<&UiSourceNode> {
        self.nodes.get(index as usize)
    }

    /// The document element the parser produced.
    pub fn root(&self) -> u32 {
        self.root
    }

    /// The `<body>` element, or the document element when the markup has none.
    pub fn body(&self) -> u32 {
        self.element_by_tag("body").unwrap_or(self.root)
    }

    /// The first element with tag `tag`, in document order.
    pub fn element_by_tag(&self, tag: &str) -> Option<u32> {
        self.nodes
            .iter()
            .position(|node| node.element().is_some_and(|element| element.tag == tag))
            .map(|index| index as u32)
    }

    /// Every element with tag `tag`, in document order.
    pub fn elements_by_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = u32> + 'a {
        self.nodes
            .iter()
            .enumerate()
            .filter(move |(_, node)| node.element().is_some_and(|element| element.tag == tag))
            .map(|(index, _)| index as u32)
    }

    /// The text children of `index`, concatenated, or `None` when the element
    /// has none.
    pub fn direct_text(&self, index: u32) -> Option<String> {
        let node = self.node(index)?;
        let mut text = String::new();
        for child in &node.children {
            if let Some(run) = self.node(*child).and_then(UiSourceNode::text) {
                text.push_str(run);
            }
        }
        (!text.is_empty()).then_some(text)
    }

    /// The `href` of every `<link rel="stylesheet">`, in document order.
    pub fn stylesheet_links(&self) -> Vec<&str> {
        self.elements_by_tag("link")
            .filter(|index| {
                self.attribute(*index, "rel")
                    .is_some_and(|rel| rel.eq_ignore_ascii_case("stylesheet"))
            })
            .filter_map(|index| self.attribute(index, "href"))
            .map(str::trim)
            .filter(|href| !href.is_empty())
            .collect()
    }

    /// The value of `name` on the element at `index`.
    pub fn attribute(&self, index: u32, name: &str) -> Option<&str> {
        self.node(index)?.element()?.attribute(name)
    }
}

/// One node of an authored document.
#[derive(Clone, Debug, PartialEq)]
pub struct UiSourceNode {
    /// The node's parent, or `None` for the document element.
    pub parent: Option<u32>,
    /// The node's children, in source order.
    pub children: Vec<u32>,
    /// The source line the node was authored on, counting from one.
    pub line: u32,
    /// What the author wrote.
    pub kind: UiSourceNodeKind,
}

impl UiSourceNode {
    /// This node's element, or `None` when it is text.
    pub fn element(&self) -> Option<&UiSourceElement> {
        match &self.kind {
            UiSourceNodeKind::Element(element) => Some(element),
            UiSourceNodeKind::Text(_) => None,
        }
    }

    /// This node's text, or `None` when it is an element.
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            UiSourceNodeKind::Text(text) => Some(text),
            UiSourceNodeKind::Element(_) => None,
        }
    }
}

/// The two things an author writes.
#[derive(Clone, Debug, PartialEq)]
pub enum UiSourceNodeKind {
    /// An element with its attributes.
    Element(UiSourceElement),
    /// A run of text.
    Text(String),
}

/// One authored element.
#[derive(Clone, Debug, PartialEq)]
pub struct UiSourceElement {
    /// The tag name, lowercased by the HTML parser.
    pub tag: String,
    /// The authored attributes, in source order.
    pub attributes: Vec<(String, String)>,
}

impl UiSourceElement {
    /// The value of the attribute named `name`.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(attribute, _)| attribute == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Parse `markup` into its authored source tree.
pub fn parse_ui_source(markup: &str) -> UiSourceDocument {
    let (nodes, root) = parse_source(markup);
    UiSourceDocument { nodes, root }
}

#[cfg(test)]
#[path = "tests/source/mod.rs"]
mod tests;
