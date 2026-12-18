//! The authored source tree: what the markup says, and nothing else.
//!
//! This is the only HTML parse in the engine. It produces authored facts -
//! tags, attributes, text, and the line each came from - with no runtime state
//! attached, so the same tree serves compilation, diagnostics, and the editor.

mod composition;
// Rebasing an imported file's links onto the entry happens as its styles compile.
#[cfg(any(feature = "authoring", test))]
pub(crate) mod resources;
mod sink;

pub use composition::{load_ui_source, resolve_ui_source};

use std::fmt;

use crate::source::sink::parse_source;

/// The authored attribute that names an element inside its document.
///
/// One statement of the identity attribute: the compiler reads it here, and
/// every reader that stamps or preserves an identity -- the editor included --
/// names it from here rather than spelling the string again.
pub const LOCAL_ID_ATTRIBUTE: &str = "acacia-id";

/// One authored document, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct UISourceDocument {
    nodes: Vec<UISourceNode>,
    root: u32,
    documents: Vec<String>,
    pub(crate) imports_resolved: bool,
    /// Whether the entry document is in quirks mode.
    pub(crate) quirks: bool,
    /// Each `<link rel="acacia-component">` that loaded a file, as the link's
    /// node and the loaded file's document index. A file imported twice is
    /// loaded at its first import only, so only that link is here.
    pub(crate) imports: Vec<(u32, u32)>,
}

impl UISourceDocument {
    /// Source files in this composition; index zero is the entry document.
    pub fn documents(&self) -> &[String] {
        &self.documents
    }

    pub fn document(&self, index: u32) -> Option<&str> {
        self.documents.get(index as usize).map(String::as_str)
    }

    /// Rename every source file of this composition, entry first.
    ///
    /// The loader names each file by its canonical path. A caller that records
    /// the compiled document somewhere that path does not travel, such as an
    /// import naming each file by its project key, renames them before
    /// compiling. Compilation reads only these names, never the files again.
    pub fn rename_documents<E>(&mut self, mut rename: impl FnMut(&str) -> Result<String, E>) -> Result<(), E> {
        for document in &mut self.documents {
            *document = rename(document)?;
        }
        Ok(())
    }

    /// Every node, in document order.
    pub fn nodes(&self) -> &[UISourceNode] {
        &self.nodes
    }

    /// The node at `index`.
    pub fn node(&self, index: u32) -> Option<&UISourceNode> {
        self.nodes.get(index as usize)
    }

    /// The document element the parser produced.
    pub fn root(&self) -> u32 {
        self.root
    }

    /// The `<html>` element, or `<body>` / document element when the markup has none.
    pub fn html(&self) -> u32 {
        self.elements_by_tag("html")
            .find(|index| *index != self.root && self.node(*index).is_some_and(|node| node.document == 0))
            .unwrap_or_else(|| self.body())
    }

    /// The `<body>` element, or the document element when the markup has none.
    pub fn body(&self) -> u32 {
        self.elements_by_tag("body")
            .find(|index| self.node(*index).is_some_and(|node| node.document == 0))
            .unwrap_or(self.root)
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
            if let Some(run) = self.node(*child).and_then(UISourceNode::text) {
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

    /// The authored lines the node at `index` covers.
    pub fn range(&self, index: u32) -> Option<UISourceRange> {
        self.node(index).map(UISourceNode::range)
    }
}

/// The authored lines something covers, counting from one.
///
/// A range is the source a reader is being pointed at: one line for a void
/// element or a run of text written on one, and from where an element opens
/// through the last line of what it holds otherwise. Line zero is the document
/// as a whole, which is what a problem with no place in the markup is reported
/// against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct UISourceRange {
    /// Index into the source composition's document table.
    pub document: u32,
    /// The first line covered.
    pub start: u32,
    /// The last line covered, never before `start`.
    pub end: u32,
}

impl UISourceRange {
    /// The range covering `line` alone.
    pub const fn line(line: u32) -> Self {
        Self {
            document: 0,
            start: line,
            end: line,
        }
    }

    /// The range from `start` through `end`, or `start` alone when the two
    /// arrive out of order.
    pub const fn new(start: u32, end: u32) -> Self {
        Self {
            document: 0,
            start,
            end: if end > start { end } else { start },
        }
    }

    pub const fn in_document(mut self, document: u32) -> Self {
        self.document = document;
        self
    }

    /// Whether this range covers one line.
    pub const fn is_single_line(self) -> bool {
        self.start == self.end
    }

    /// Whether this range names a place in the markup at all.
    pub const fn is_document(self) -> bool {
        self.start == 0
    }
}

impl fmt::Display for UISourceRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_single_line() {
            return write!(f, "line {}", self.start);
        }
        write!(f, "lines {}-{}", self.start, self.end)
    }
}

/// One node of an authored document.
#[derive(Clone, Debug, PartialEq)]
pub struct UISourceNode {
    /// Index of the file this node was authored in.
    pub document: u32,
    /// The node's parent, or `None` for the document element.
    pub parent: Option<u32>,
    /// The node's children, in source order.
    pub children: Vec<u32>,
    /// The source line the node was authored on, counting from one.
    pub line: u32,
    /// The last source line the node covers: the last line of what it holds,
    /// or `line` again for a void element and a run of text written on one.
    pub end_line: u32,
    /// What the author wrote.
    pub kind: UISourceNodeKind,
}

impl UISourceNode {
    /// The authored lines this node covers.
    pub fn range(&self) -> UISourceRange {
        UISourceRange::new(self.line, self.end_line).in_document(self.document)
    }

    /// This node's element, or `None` when it is text.
    pub fn element(&self) -> Option<&UISourceElement> {
        match &self.kind {
            UISourceNodeKind::Element(element) => Some(element),
            UISourceNodeKind::Text(_) => None,
        }
    }

    /// This node's text, or `None` when it is an element.
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            UISourceNodeKind::Text(text) => Some(text),
            UISourceNodeKind::Element(_) => None,
        }
    }
}

/// The two things an author writes.
#[derive(Clone, Debug, PartialEq)]
pub enum UISourceNodeKind {
    /// An element with its attributes.
    Element(UISourceElement),
    /// A run of text.
    Text(String),
}

/// One authored element.
#[derive(Clone, Debug, PartialEq)]
pub struct UISourceElement {
    /// The tag name, lowercased by the HTML parser.
    pub tag: String,
    /// The authored attributes, in source order.
    pub attributes: Vec<(String, String)>,
}

impl UISourceElement {
    /// The value of the attribute named `name`.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(attribute, _)| attribute == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Parse `markup` into its authored source tree.
pub fn parse_ui_source(markup: &str) -> UISourceDocument {
    let parsed = parse_source(markup);
    UISourceDocument {
        nodes: parsed.nodes,
        root: parsed.root,
        documents: vec![String::new()],
        imports_resolved: false,
        quirks: parsed.quirks,
        imports: Vec::new(),
    }
}

#[cfg(test)]
#[path = "tests/source/mod.rs"]
mod tests;
