use std::borrow::Cow;
use std::cell::{Ref, RefCell};

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, QualName};
use markup5ever::{local_name, ns};

use crate::dom::{DomNode, DomTree};

struct SinkData {
    nodes: Vec<DomNode>,
    qual_names: Vec<Option<QualName>>,
}

struct DomSink {
    data: RefCell<SinkData>,
}

impl DomSink {
    fn new() -> Self {
        let root = DomNode::new("html");
        let root_name = QualName::new(None, ns!(html), local_name!("html"));
        Self {
            data: RefCell::new(SinkData {
                nodes: vec![root],
                qual_names: vec![Some(root_name)],
            }),
        }
    }
}

fn append_text_node(data: &mut SinkData, parent: usize, text: StrTendril) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = data.nodes[parent].children.last().copied() {
        if let Some(existing) = data.nodes[last as usize].text_mut() {
            existing.push_str(&text);
            return;
        }
    }
    let index = data.nodes.len();
    let mut node = DomNode::new_text(text.to_string());
    node.parent = Some(parent as u32);
    data.nodes.push(node);
    data.qual_names.push(None);
    data.nodes[parent].children.push(index as u32);
}

fn insert_text_node(data: &mut SinkData, parent: usize, position: usize, text: StrTendril) {
    if text.is_empty() {
        return;
    }
    let index = data.nodes.len();
    let mut node = DomNode::new_text(text.to_string());
    node.parent = Some(parent as u32);
    data.nodes.push(node);
    data.qual_names.push(None);
    data.nodes[parent].children.insert(position, index as u32);
}

impl TreeSink for DomSink {
    type Handle = usize;
    type Output = DomTree;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> DomTree {
        let data = self.data.into_inner();
        DomTree {
            nodes: data.nodes,
            root: 0,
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
        let tag = name.local.as_ref();
        let index = data.nodes.len();
        data.nodes.push(DomNode::new(tag));
        data.qual_names.push(Some(name));

        let node = &mut data.nodes[index];
        for attr in &attrs {
            let attr_name = attr.name.local.as_ref().to_owned();
            let attr_value = attr.value.to_string();
            if attr_name == "id" {
                node.id = Some(attr_value.clone());
            } else if attr_name == "class" {
                node.classes = attr_value.split_whitespace().map(String::from).collect();
            }
            node.attributes.push((attr_name, attr_value));
        }
        index
    }

    fn create_comment(&self, _text: StrTendril) -> usize {
        let mut data = self.data.borrow_mut();
        let index = data.nodes.len();
        data.nodes.push(DomNode::new(""));
        data.qual_names.push(None);
        index
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> usize {
        let mut d = self.data.borrow_mut();
        let index = d.nodes.len();
        d.nodes.push(DomNode::new(""));
        d.qual_names.push(None);
        index
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        let mut data = self.data.borrow_mut();
        match child {
            NodeOrText::AppendNode(node_idx) => {
                if data.qual_names[node_idx].is_none() {
                    return;
                }
                data.nodes[node_idx].parent = Some(*parent as u32);
                data.nodes[*parent].children.push(node_idx as u32);
            }
            NodeOrText::AppendText(text) => append_text_node(&mut data, *parent, text),
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &usize,
        _prev_element: &usize,
        child: NodeOrText<usize>,
    ) {
        self.append(element, child);
    }

    fn append_doctype_to_document(
        &self,
        _name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
    }

    fn get_template_contents(&self, target: &usize) -> usize {
        *target
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        *x == *y
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &usize, new_node: NodeOrText<usize>) {
        let mut data = self.data.borrow_mut();
        let sibling_idx = *sibling;
        if let Some(parent_idx) = data.nodes[sibling_idx].parent {
            let pos = data.nodes[parent_idx as usize]
                .children
                .iter()
                .position(|&c| c == sibling_idx as u32)
                .unwrap_or(data.nodes[parent_idx as usize].children.len());

            match new_node {
                NodeOrText::AppendNode(node_idx) => {
                    if data.qual_names[node_idx].is_none() {
                        return;
                    }
                    data.nodes[node_idx].parent = Some(parent_idx);
                    data.nodes[parent_idx as usize]
                        .children
                        .insert(pos, node_idx as u32);
                }
                NodeOrText::AppendText(text) => {
                    insert_text_node(&mut data, parent_idx as usize, pos, text)
                }
            }
        }
    }

    fn add_attrs_if_missing(&self, target: &usize, attrs: Vec<Attribute>) {
        let mut data = self.data.borrow_mut();
        let node = &mut data.nodes[*target];
        for attr in attrs {
            let name = attr.name.local.as_ref().to_owned();
            if !node.attributes.iter().any(|(n, _)| n == &name) {
                let value = attr.value.to_string();
                if name == "id" {
                    node.id = Some(value.clone());
                } else if name == "class" {
                    node.classes = value.split_whitespace().map(String::from).collect();
                }
                node.attributes.push((name, value));
            }
        }
    }

    fn remove_from_parent(&self, target: &usize) {
        let mut data = self.data.borrow_mut();
        let target_idx = *target;
        if let Some(parent_idx) = data.nodes[target_idx].parent {
            data.nodes[parent_idx as usize]
                .children
                .retain(|&c| c != target_idx as u32);
            data.nodes[target_idx].parent = None;
        }
    }

    fn reparent_children(&self, node: &usize, new_parent: &usize) {
        let mut data = self.data.borrow_mut();
        let children: Vec<u32> = data.nodes[*node].children.clone();
        data.nodes[*node].children.clear();
        for child_idx in children {
            data.nodes[child_idx as usize].parent = Some(*new_parent as u32);
            data.nodes[*new_parent].children.push(child_idx);
        }
    }

    fn mark_script_already_started(&self, _node: &usize) {}

    fn pop(&self, _node: &usize) {}

    fn associate_with_form(
        &self,
        _target: &usize,
        _form: &usize,
        _nodes: (&usize, Option<&usize>),
    ) {
    }

    fn is_mathml_annotation_xml_integration_point(&self, _handle: &usize) -> bool {
        false
    }

    fn set_current_line(&self, _line_number: u64) {}
}

pub fn parse_html(html: &str) -> DomTree {
    let sink = DomSink::new();
    let opts = html5ever::ParseOpts::default();
    html5ever::parse_document(sink, opts)
        .from_utf8()
        .one(html.as_bytes())
}
