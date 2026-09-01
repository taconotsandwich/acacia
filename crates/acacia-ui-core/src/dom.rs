use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, DomAccess, PseudoState};

#[derive(Debug, Clone)]
pub struct DomNode {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attributes: Vec<(String, String)>,
    pub text_content: Option<String>,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub dirty: DirtyFlags,
    pub pseudo_state: PseudoState,
    pub computed_style: ComputedStyle,
    pub taffy_node: Option<taffy::NodeId>,
    /// Scroll offset for elements with `overflow: scroll`. [x, y] in pixels.
    pub scroll_offset: [f32; 2],
}

impl DomNode {
    pub fn new(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            id: None,
            classes: Vec::new(),
            attributes: Vec::new(),
            text_content: None,
            parent: None,
            children: Vec::new(),
            dirty: DirtyFlags::all(),
            pseudo_state: PseudoState::empty(),
            computed_style: ComputedStyle::default(),
            taffy_node: None,
            scroll_offset: [0.0, 0.0],
        }
    }

    /// Read an attribute's value by name, or `None` when the attribute is
    /// absent. Attributes are the on-node store for authored *and* runtime
    /// control state (`checked`, `value`, `min`, `max`, `disabled`), mirroring
    /// how the `<video>` control rides its playback state on attributes: the
    /// authored markup seeds the initial value and native interaction mutates
    /// only this in-memory runtime instance, never the `.html` on disk.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(attr_name, _)| attr_name == name)
            .map(|(_, value)| value.as_str())
    }

    /// Set an attribute on the runtime node, replacing any existing value.
    /// This mutates only the runtime DOM instance; it is never written back to
    /// the authored document (the engine forbids runtime document authoring).
    pub fn set_attribute(&mut self, name: &str, value: &str) {
        if let Some(slot) = self
            .attributes
            .iter_mut()
            .find(|(attr_name, _)| attr_name == name)
        {
            slot.1 = value.to_owned();
        } else {
            self.attributes.push((name.to_owned(), value.to_owned()));
        }
    }

    /// Whether this control is checked. A `checked` attribute counts as checked
    /// unless its value is exactly `"false"`, so authored `checked`,
    /// `checked="true"`, and `checked="checked"` are all on while the native
    /// toggle path writes an explicit `"true"`/`"false"`.
    ///
    /// This is the queryable accessor the `:checked` style-resolution wave (W16)
    /// builds on; it deliberately lives on the node so a future `DomAccess`
    /// method can surface it to the selector engine.
    pub fn is_checked(&self) -> bool {
        matches!(self.attribute("checked"), Some(value) if value != "false")
    }

    /// Whether this control is disabled and must not respond to input. A
    /// `disabled` attribute disables the control unless its value is exactly
    /// `"false"`. Disabled is authored-only — native interaction never toggles
    /// it — and is the queryable accessor the `:disabled` style wave (W16)
    /// builds on.
    pub fn is_disabled(&self) -> bool {
        matches!(self.attribute("disabled"), Some(value) if value != "false")
    }
}

#[derive(Clone)]
pub struct DomTree {
    pub nodes: Vec<DomNode>,
    pub root: u32,
}

impl DomTree {
    pub fn new() -> Self {
        let root_node = DomNode::new("html");
        Self {
            nodes: vec![root_node],
            root: 0,
        }
    }

    pub fn add_node(&mut self, parent: u32, tag: &str) -> u32 {
        let index = self.nodes.len() as u32;
        let mut node = DomNode::new(tag);
        node.parent = Some(parent);
        self.nodes.push(node);
        self.nodes[parent as usize].children.push(index);
        index
    }

    pub fn node(&self, index: u32) -> &DomNode {
        &self.nodes[index as usize]
    }

    pub fn node_mut(&mut self, index: u32) -> &mut DomNode {
        &mut self.nodes[index as usize]
    }

    pub fn mark_dirty(&mut self, index: u32, flags: DirtyFlags) {
        self.nodes[index as usize].dirty |= flags;
        // Propagate LAYOUT_DIRTY up to ancestors
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            let mut current = self.nodes[index as usize].parent;
            while let Some(parent_idx) = current {
                let parent = &mut self.nodes[parent_idx as usize];
                if parent.dirty.contains(DirtyFlags::LAYOUT_DIRTY) {
                    break;
                }
                parent.dirty |= DirtyFlags::LAYOUT_DIRTY;
                current = parent.parent;
            }
        }
        // Propagate STYLE_DIRTY down to all descendants without recursive calls.
        if flags.intersects(DirtyFlags::STYLE_DIRTY) {
            let mut stack = Vec::new();
            stack.extend_from_slice(&self.nodes[index as usize].children);
            while let Some(child_idx) = stack.pop() {
                let child = &self.nodes[child_idx as usize];
                stack.extend_from_slice(&child.children);
                self.nodes[child_idx as usize].dirty |= DirtyFlags::STYLE_DIRTY;
            }
        }
    }

    /// Simple CSS selector matching. Supports: tag name, .class, #id.
    /// Walks the tree depth-first, returns the first match.
    pub fn query_selector(&self, selector: &str) -> Option<u32> {
        let selector = selector.trim();
        let mut stack = vec![self.root];
        while let Some(idx) = stack.pop() {
            let node = &self.nodes[idx as usize];
            if matches_simple_selector(node, selector) {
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

fn matches_simple_selector(node: &DomNode, selector: &str) -> bool {
    if let Some(id) = selector.strip_prefix('#') {
        node.id.as_deref() == Some(id)
    } else if let Some(class) = selector.strip_prefix('.') {
        node.classes.iter().any(|c| c == class)
    } else {
        node.tag == selector
    }
}

impl DomAccess for DomTree {
    fn tag(&self, idx: u32) -> &str {
        &self.nodes[idx as usize].tag
    }

    fn id(&self, idx: u32) -> Option<&str> {
        self.nodes[idx as usize].id.as_deref()
    }

    fn classes(&self, idx: u32) -> &[String] {
        &self.nodes[idx as usize].classes
    }

    fn pseudo_state(&self, idx: u32) -> PseudoState {
        self.nodes[idx as usize].pseudo_state
    }

    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.nodes[idx as usize].parent
    }

    fn children(&self, idx: u32) -> &[u32] {
        &self.nodes[idx as usize].children
    }

    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.nodes[idx as usize].attribute(name)
    }

    fn inline_style(&self, idx: u32) -> Option<&str> {
        self.nodes[idx as usize]
            .attributes
            .iter()
            .find(|(name, _)| name == "style")
            .map(|(_, value)| value.as_str())
    }

    fn inline_style_properties(&self, idx: u32) -> Vec<(String, String)> {
        self.nodes[idx as usize]
            .attributes
            .iter()
            .filter_map(|(name, value)| {
                name.strip_prefix("style:")
                    .map(|property| (property.to_owned(), value.clone()))
            })
            .collect()
    }

    fn is_checked(&self, idx: u32) -> bool {
        self.nodes[idx as usize].is_checked()
    }

    fn is_disabled(&self, idx: u32) -> bool {
        self.nodes[idx as usize].is_disabled()
    }
}
