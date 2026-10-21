use std::collections::{HashMap, HashSet};

use acacia_ui_layout::computed_to_taffy;

use crate::mounted::MountedUiInstance;

use super::{context_box, discover_subtree, Discovery};

impl MountedUiInstance {
    /// Keep the arena and its measured boxes while reconciling one changed
    /// child list and the inline contexts that own it.
    pub(crate) fn retain_layout_subtree(&mut self, mut root: u32) {
        let initial = self.nodes[self.root() as usize].taffy_node.is_none();
        for (index, node) in self.nodes.iter_mut().enumerate() {
            if node.taffy_node.is_none() {
                #[cfg(any(test, feature = "test-support"))]
                crate::test_support::record(crate::test_support::Work::LayoutNode(index as u32));
                node.taffy_node = Some(
                    self.layout_tree
                        .add_node(computed_to_taffy(&node.computed_style), index as u32),
                );
            }
        }
        if initial {
            root = self.root();
            self.layout_tree
                .set_root(self.nodes[root as usize].taffy_node.unwrap());
        } else if let Some(owner) = self.inline_layout.context_root(root) {
            root = owner;
        }
        let mut nodes = HashSet::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            nodes.insert(node);
            stack.extend_from_slice(&self.dom.nodes[node as usize].children);
        }
        let mut discovery = Discovery::default();
        discover_subtree(self.view(), root, &mut discovery);
        let obsolete: Vec<_> = self
            .inline_layout
            .contexts
            .keys()
            .copied()
            .filter(|node| nodes.contains(node) && !discovery.roots.contains(node))
            .collect();
        for node in obsolete {
            let context = self.inline_layout.contexts.remove(&node).unwrap();
            self.layout_tree.set_children(context.taffy_node, &[]);
            self.inline_layout.retired_contexts.insert(node, context);
        }
        for &node in &discovery.roots {
            if !self.inline_layout.contexts.contains_key(&node) {
                let context = self
                    .inline_layout
                    .retired_contexts
                    .remove(&node)
                    .unwrap_or_else(|| context_box(&mut self.layout_tree, node));
                self.inline_layout.contexts.insert(node, context);
            }
        }
        self.inline_layout
            .managed_by
            .retain(|node, owner| !nodes.contains(node) && !nodes.contains(owner));
        self.inline_layout
            .box_owner
            .retain(|node, owner| (*node == root || !nodes.contains(node)) && !nodes.contains(owner));
        self.inline_layout.managed_by.extend(discovery.managed_by);
        self.inline_layout.box_owner.extend(discovery.box_owner);

        let mut lists = HashMap::new();
        for &node in &nodes {
            let mut children = Vec::new();
            if let Some(context) = self.inline_layout.contexts.get(&node) {
                children.push(context.taffy_node);
                let boxes = self
                    .inline_layout
                    .box_owner
                    .iter()
                    .filter_map(|(&child, &owner)| (owner == node).then_some(child));
                let mut boxes: Vec<_> = boxes.collect();
                // Inline box order follows the DOM, including nested spans.
                boxes.sort_by_key(|&child| source_position(self, node, child));
                lists.insert(
                    context.taffy_node,
                    boxes
                        .into_iter()
                        .filter_map(|child| self.nodes[child as usize].taffy_node)
                        .collect::<Vec<_>>(),
                );
            } else if !self.inline_layout.manages(node) {
                children.extend(
                    self.dom.nodes[node as usize]
                        .children
                        .iter()
                        .filter(|child| {
                            !self.inline_layout.manages(**child)
                                && !self.inline_layout.box_owner.contains_key(child)
                        })
                        .filter_map(|&child| self.nodes[child as usize].taffy_node),
                );
            }
            self.generated.bracket(node, &mut children);
            lists.insert(self.nodes[node as usize].taffy_node.unwrap(), children);
        }
        let changed: Vec<_> = lists
            .into_iter()
            .filter(|(parent, children)| self.layout_tree.children(*parent) != *children)
            .collect();
        // Detach first: moving a child to a different anonymous owner must not
        // leave the old owner's detach overwriting its new parent relation.
        for (parent, _) in &changed {
            self.layout_tree.set_children(*parent, &[]);
        }
        for (parent, children) in changed {
            self.layout_tree.set_children(parent, &children);
        }
    }
}

fn source_position(state: &MountedUiInstance, root: u32, target: u32) -> Vec<usize> {
    let mut node = target;
    let mut position = Vec::new();
    while node != root {
        let Some(parent) = state.dom.nodes[node as usize].parent else {
            break;
        };
        position.push(
            state.dom.nodes[parent as usize]
                .children
                .iter()
                .position(|&child| child == node)
                .unwrap(),
        );
        node = parent;
    }
    position.reverse();
    position
}
