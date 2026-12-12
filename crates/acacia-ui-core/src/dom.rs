use acacia_ui_api::UiEventSet;
use acacia_ui_style::Declaration;
mod select;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomNodeKind {
    Element,
    Text(String),
}

#[derive(Debug, Clone)]
pub struct DomNode {
    pub kind: DomNodeKind,
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    /// The authored `acacia-id`, the name a consumer addresses this
    /// element by inside its document.
    pub local_id: Option<String>,
    pub attributes: Vec<(String, String)>,
    /// The authored `style` attribute, parsed once when the document was
    /// compiled.
    pub inline_style: Vec<Declaration>,
    /// The events this element asked to hear from its descendants, one bit
    /// per `(event, phase)` pair.
    pub on_events: UiEventSet,
    /// The events that go no further up than this element, one bit per
    /// `(event, phase)` pair.
    pub stop_events: UiEventSet,
    /// Events observed at this element on the way to their target.
    pub capture_events: UiEventSet,
    /// Events that stop at this element on the way to their target.
    pub capture_stop_events: UiEventSet,
    /// Whether this element is the compiler-synthesized picker node inside a `<select>`.
    pub is_select_picker: bool,
    pub parent: Option<u32>,
    /// Element and text children in source order.
    pub children: Vec<u32>,
}

impl DomNode {
    pub fn new(tag: &str) -> Self {
        Self {
            kind: DomNodeKind::Element,
            tag: tag.to_owned(),
            id: None,
            classes: Vec::new(),
            local_id: None,
            attributes: Vec::new(),
            inline_style: Vec::new(),
            on_events: UiEventSet::EMPTY,
            stop_events: UiEventSet::EMPTY,
            capture_events: UiEventSet::EMPTY,
            capture_stop_events: UiEventSet::EMPTY,
            is_select_picker: false,
            parent: None,
            children: Vec::new(),
        }
    }

    pub fn new_text(text: impl Into<String>) -> Self {
        let mut node = Self::new("");
        node.kind = DomNodeKind::Text(text.into());
        node
    }

    pub fn is_element(&self) -> bool {
        matches!(self.kind, DomNodeKind::Element)
    }

    pub fn is_text(&self) -> bool {
        matches!(self.kind, DomNodeKind::Text(_))
    }

    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            DomNodeKind::Text(text) => Some(text),
            DomNodeKind::Element => None,
        }
    }

    /// Read an authored attribute's value by name, or `None` when the attribute
    /// is absent.
    ///
    /// This is what the document says. What a mounted instance made of it —
    /// a control that was toggled, a value that was typed — is the instance's,
    /// and is read through the instance instead.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(attr_name, _)| attr_name == name)
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Clone)]
pub struct DomTree {
    pub nodes: Vec<DomNode>,
    pub root: u32,
    /// Union of the target and bubble listener masks.
    pub any_on_events: UiEventSet,
    /// Union of the target and bubble stop masks.
    pub any_stop_events: UiEventSet,
    /// Union of the capture listener masks.
    pub any_capture_events: UiEventSet,
    /// Union of the capture stop masks.
    pub any_capture_stop_events: UiEventSet,
}

impl DomTree {
    pub fn new() -> Self {
        Self::from_nodes(vec![DomNode::new("html")], 0)
    }

    /// Take an authored tree and summarize its listener masks.
    pub fn from_nodes(nodes: Vec<DomNode>, root: u32) -> Self {
        let mut tree = Self {
            nodes,
            root,
            any_on_events: UiEventSet::EMPTY,
            any_stop_events: UiEventSet::EMPTY,
            any_capture_events: UiEventSet::EMPTY,
            any_capture_stop_events: UiEventSet::EMPTY,
        };
        for node in &tree.nodes {
            tree.any_on_events |= node.on_events;
            tree.any_stop_events |= node.stop_events;
            tree.any_capture_events |= node.capture_events;
            tree.any_capture_stop_events |= node.capture_stop_events;
        }
        tree
    }

    pub fn add_node(&mut self, parent: u32, tag: &str) -> u32 {
        let index = self.nodes.len() as u32;
        let mut node = DomNode::new(tag);
        node.parent = Some(parent);
        self.nodes.push(node);
        self.nodes[parent as usize].children.push(index);
        index
    }

    pub fn add_text(&mut self, parent: u32, text: impl Into<String>) -> u32 {
        let index = self.nodes.len() as u32;
        let mut node = DomNode::new_text(text);
        node.parent = Some(parent);
        self.nodes.push(node);
        self.nodes[parent as usize].children.push(index);
        index
    }

    pub fn element_children(&self, parent: u32) -> impl Iterator<Item = u32> + '_ {
        self.nodes[parent as usize]
            .children
            .iter()
            .copied()
            .filter(|child| self.nodes[*child as usize].is_element())
    }

    pub fn direct_text_nodes(&self, parent: u32) -> impl Iterator<Item = u32> + '_ {
        self.nodes[parent as usize]
            .children
            .iter()
            .copied()
            .filter(|child| self.nodes[*child as usize].is_text())
    }

    pub fn direct_text_content(&self, parent: u32) -> Option<String> {
        let mut content = String::new();
        let mut found = false;
        for child in self.direct_text_nodes(parent) {
            if let Some(text) = self.nodes[child as usize].text() {
                content.push_str(text);
                found = true;
            }
        }
        found.then_some(content)
    }

    pub fn node(&self, index: u32) -> &DomNode {
        &self.nodes[index as usize]
    }

    pub fn node_mut(&mut self, index: u32) -> &mut DomNode {
        &mut self.nodes[index as usize]
    }

    /// Walks the tree depth-first, returns the first match.
    pub fn query_selector(&self, selector: &str) -> Option<u32> {
        let selectors = acacia_ui_style::parse_selector_list(selector).ok()?;
        let mut stack = vec![self.root];
        while let Some(idx) = stack.pop() {
            let node = &self.nodes[idx as usize];
            if node.is_element() && selectors.iter().any(|selector| selector.matches(self, idx)) {
                return Some(idx);
            }
            // Push children in reverse so we process left-to-right
            for &child in node.children.iter().rev() {
                stack.push(child);
            }
        }
        None
    }
}

impl Default for DomTree {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether two trees say the same thing.
///
/// A tree is what a document says; what a mounted instance made of it lives on
/// the instance and is not compared here. This is how a rebuild decides whether
/// anything actually changed.
pub fn content_matches(left: &DomTree, right: &DomTree) -> bool {
    left.root == right.root
        && left.nodes.len() == right.nodes.len()
        && left
            .nodes
            .iter()
            .zip(&right.nodes)
            .all(|(left, right)| node_content_matches(left, right))
}

fn node_content_matches(left: &DomNode, right: &DomNode) -> bool {
    left.kind == right.kind
        && left.tag == right.tag
        && left.id == right.id
        && left.classes == right.classes
        && left.local_id == right.local_id
        && left.attributes == right.attributes
        && left.inline_style == right.inline_style
        && left.on_events == right.on_events
        && left.stop_events == right.stop_events
        && left.capture_events == right.capture_events
        && left.capture_stop_events == right.capture_stop_events
        && left.is_select_picker == right.is_select_picker
        && left.parent == right.parent
        && left.children == right.children
}

#[cfg(test)]
#[path = "tests/dom/mod.rs"]
mod tests;
