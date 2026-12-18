//! The html5ever tree sink that builds an authored source tree.

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell};

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, QualName};
use markup5ever::{local_name, ns};

use crate::source::{UISourceElement, UISourceNode, UISourceNodeKind};

struct SinkData {
    nodes: Vec<UISourceNode>,
    /// The qualified name of each node, or `None` for a node that is not an
    /// element. Comments and processing instructions keep a slot so handles
    /// stay stable, and are never appended to a parent.
    qual_names: Vec<Option<QualName>>,
}

struct SourceSink {
    data: RefCell<SinkData>,
    line: Cell<u32>,
    quirks: Cell<bool>,
}

impl SourceSink {
    fn new() -> Self {
        let root = element_node("html", 1);
        let root_name = QualName::new(None, ns!(html), local_name!("html"));
        Self {
            data: RefCell::new(SinkData {
                nodes: vec![root],
                qual_names: vec![Some(root_name)],
            }),
            line: Cell::new(1),
            quirks: Cell::new(false),
        }
    }
}

fn element_node(tag: &str, line: u32) -> UISourceNode {
    UISourceNode {
        document: 0,
        parent: None,
        children: Vec::new(),
        line,
        end_line: line,
        kind: UISourceNodeKind::Element(UISourceElement {
            tag: tag.to_owned(),
            attributes: Vec::new(),
        }),
    }
}

/// A run of text ending on `line`.
///
/// The tokenizer reports where a token ends, so a run written across several
/// lines began as many lines earlier as it holds newlines.
fn text_node(text: String, line: u32) -> UISourceNode {
    UISourceNode {
        document: 0,
        parent: None,
        children: Vec::new(),
        line: line.saturating_sub(newlines(&text)),
        end_line: line,
        kind: UISourceNodeKind::Text(text),
    }
}

/// How many lines a run of text carries past the one it starts on.
fn newlines(text: &str) -> u32 {
    text.bytes().filter(|byte| *byte == b'\n').count() as u32
}

fn push_attributes(node: &mut UISourceNode, attrs: &[Attribute], skip_existing: bool) {
    let UISourceNodeKind::Element(element) = &mut node.kind else {
        return;
    };
    for attr in attrs {
        let name = attr.name.local.to_string();
        if skip_existing && element.attributes.iter().any(|(known, _)| known == &name) {
            continue;
        }
        element.attributes.push((name, attr.value.to_string()));
    }
}

fn insert_text(data: &mut SinkData, parent: usize, position: usize, text: StrTendril, line: u32) {
    if text.is_empty() {
        return;
    }
    // HTML's insert-a-character algorithm extends the preceding text node
    // at the adjusted insertion location, including before a table.
    if position > 0 {
        let previous = data.nodes[parent].children[position - 1] as usize;
        let node = &mut data.nodes[previous];
        if let UISourceNodeKind::Text(existing) = &mut node.kind {
            existing.push_str(&text);
            node.end_line = node.end_line.max(line);
            return;
        }
    }
    let index = data.nodes.len();
    let mut node = text_node(text.to_string(), line);
    node.parent = Some(parent as u32);
    data.nodes.push(node);
    data.qual_names.push(None);
    data.nodes[parent].children.insert(position, index as u32);
}

fn detach(data: &mut SinkData, node: usize) {
    if let Some(parent) = data.nodes[node].parent.take() {
        data.nodes[parent as usize]
            .children
            .retain(|child| *child != node as u32);
    }
}

impl TreeSink for SourceSink {
    type Handle = usize;
    type Output = ParsedSource;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> ParsedSource {
        ParsedSource {
            nodes: self.data.into_inner().nodes,
            root: 0,
            quirks: self.quirks.get(),
        }
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> usize {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Ref<'a, QualName> {
        Ref::map(self.data.borrow(), |data| {
            data.qual_names[*target]
                .as_ref()
                .expect("elem_name called on a non-element node")
        })
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _flags: ElementFlags) -> usize {
        let mut data = self.data.borrow_mut();
        let index = data.nodes.len();
        let mut node = element_node(name.local.as_ref(), self.line.get());
        push_attributes(&mut node, &attrs, false);
        data.nodes.push(node);
        data.qual_names.push(Some(name));
        index
    }

    fn create_comment(&self, _text: StrTendril) -> usize {
        let mut data = self.data.borrow_mut();
        let index = data.nodes.len();
        data.nodes.push(element_node("", self.line.get()));
        data.qual_names.push(None);
        index
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> usize {
        let mut data = self.data.borrow_mut();
        let index = data.nodes.len();
        data.nodes.push(element_node("", self.line.get()));
        data.qual_names.push(None);
        index
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        let mut data = self.data.borrow_mut();
        match child {
            NodeOrText::AppendNode(node) => {
                if data.qual_names[node].is_none() {
                    return;
                }
                detach(&mut data, node);
                data.nodes[node].parent = Some(*parent as u32);
                data.nodes[*parent].children.push(node as u32);
            }
            NodeOrText::AppendText(text) => {
                let position = data.nodes[*parent].children.len();
                insert_text(&mut data, *parent, position, text, self.line.get());
            }
        }
    }

    fn append_based_on_parent_node(&self, element: &usize, prev_element: &usize, child: NodeOrText<usize>) {
        if self.data.borrow().nodes[*element].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {}

    fn get_template_contents(&self, target: &usize) -> usize {
        *target
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        *x == *y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.quirks.set(mode == QuirksMode::Quirks);
    }

    fn append_before_sibling(&self, sibling: &usize, new_node: NodeOrText<usize>) {
        let mut data = self.data.borrow_mut();
        let sibling_index = *sibling;
        let Some(parent) = data.nodes[sibling_index].parent else {
            return;
        };
        if let NodeOrText::AppendNode(node) = &new_node {
            if data.qual_names[*node].is_none() {
                return;
            }
            detach(&mut data, *node);
        }
        let position = data.nodes[parent as usize]
            .children
            .iter()
            .position(|child| *child == sibling_index as u32)
            .expect("a node with a parent is in its child list");
        match new_node {
            NodeOrText::AppendNode(node) => {
                data.nodes[node].parent = Some(parent);
                data.nodes[parent as usize].children.insert(position, node as u32);
            }
            NodeOrText::AppendText(text) => insert_text(&mut data, parent as usize, position, text, self.line.get()),
        }
    }

    fn add_attrs_if_missing(&self, target: &usize, attrs: Vec<Attribute>) {
        let mut data = self.data.borrow_mut();
        push_attributes(&mut data.nodes[*target], &attrs, true);
    }

    fn remove_from_parent(&self, target: &usize) {
        detach(&mut self.data.borrow_mut(), *target);
    }

    fn reparent_children(&self, node: &usize, new_parent: &usize) {
        let mut data = self.data.borrow_mut();
        let children: Vec<u32> = data.nodes[*node].children.clone();
        data.nodes[*node].children.clear();
        for child in children {
            data.nodes[child as usize].parent = Some(*new_parent as u32);
            data.nodes[*new_parent].children.push(child);
        }
    }

    fn mark_script_already_started(&self, _node: &usize) {}

    fn associate_with_form(&self, _target: &usize, _form: &usize, _nodes: (&usize, Option<&usize>)) {}

    fn is_mathml_annotation_xml_integration_point(&self, _handle: &usize) -> bool {
        false
    }

    fn set_current_line(&self, line_number: u64) {
        self.line.set(line_number.min(u32::MAX as u64) as u32);
    }
}

/// Lift every node's last line to cover everything it holds.
///
/// The parser never says an element closed: a generic end tag truncates its
/// stack of open elements without telling the sink. So an element's last line
/// is the last line of what it holds, which is the line its closing tag stands
/// on whenever anything at all separates the two -- the newline before it is
/// itself a run of text the element holds.
fn close_ranges(nodes: &mut [UISourceNode], root: u32) {
    let mut order = Vec::with_capacity(nodes.len());
    let mut open = vec![root];
    while let Some(index) = open.pop() {
        order.push(index);
        open.extend(nodes[index as usize].children.iter().copied());
    }
    for index in order.into_iter().rev() {
        let node = &nodes[index as usize];
        let end = node.end_line;
        let Some(parent) = node.parent else {
            continue;
        };
        let parent = &mut nodes[parent as usize];
        if end > parent.end_line {
            parent.end_line = end;
        }
    }
}

/// What one parse produced.
pub(crate) struct ParsedSource {
    pub(crate) nodes: Vec<UISourceNode>,
    /// The index of the document element.
    pub(crate) root: u32,
    /// Whether the HTML parser put the document in quirks mode: it has no
    /// doctype, or one that asks for quirks.
    pub(crate) quirks: bool,
}

/// Parse `markup` into source nodes.
pub(crate) fn parse_source(markup: &str) -> ParsedSource {
    let sink = SourceSink::new();
    let mut parsed = html5ever::parse_document(sink, html5ever::ParseOpts::default())
        .from_utf8()
        .one(markup.as_bytes());
    close_ranges(&mut parsed.nodes, parsed.root);
    parsed
}
