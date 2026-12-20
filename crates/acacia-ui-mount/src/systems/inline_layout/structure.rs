use std::collections::{HashMap, HashSet};

use crate::mounted::MountedUIInstance;

use super::{context_box, discover_subtree};

impl MountedUIInstance {
    /// Drop all inline-formatting contexts, splits, caches, and fragments owned
    /// by nodes matching `holds`, removing their anonymous layout nodes.
    pub(crate) fn drop_inline_nodes(&mut self, holds: impl Fn(u32) -> bool) {
        let installed_roots: Vec<u32> = self
            .inline_layout
            .installed
            .keys()
            .map(|&(root, _)| root)
            .filter(|&root| holds(root))
            .collect();
        for root in installed_roots {
            super::install::discard_context(self, root);
        }

        let ctx_roots: Vec<u32> = self
            .inline_layout
            .contexts
            .keys()
            .copied()
            .filter(|&root| holds(root))
            .collect();
        for root in ctx_roots {
            if let Some(ctx) = self.inline_layout.contexts.remove(&root) {
                self.layout_tree.set_children(ctx.taffy_node, &[]);
                self.layout_tree.remove_node(ctx.taffy_node);
            }
        }

        let retired_roots: Vec<u32> = self
            .inline_layout
            .retired_contexts
            .keys()
            .copied()
            .filter(|&root| holds(root))
            .collect();
        for root in retired_roots {
            if let Some(ctx) = self.inline_layout.retired_contexts.remove(&root) {
                self.layout_tree.set_children(ctx.taffy_node, &[]);
                self.layout_tree.remove_node(ctx.taffy_node);
            }
        }

        let split_roots: Vec<u32> = self
            .inline_layout
            .splits
            .keys()
            .copied()
            .filter(|&root| holds(root))
            .collect();
        for root in split_roots {
            if let Some(split) = self.inline_layout.splits.remove(&root) {
                for ctx in split.extra_contexts {
                    self.layout_tree.set_children(ctx.taffy_node, &[]);
                    self.layout_tree.remove_node(ctx.taffy_node);
                }
            }
        }

        let retired_split_roots: Vec<u32> = self
            .inline_layout
            .retired_splits
            .keys()
            .copied()
            .filter(|&root| holds(root))
            .collect();
        for root in retired_split_roots {
            if let Some(extra) = self.inline_layout.retired_splits.remove(&root) {
                for ctx in extra {
                    self.layout_tree.set_children(ctx.taffy_node, &[]);
                    self.layout_tree.remove_node(ctx.taffy_node);
                }
            }
        }

        self.inline_layout.inline_pseudos.retain(|&(node, _), _| !holds(node));
        self.inline_layout.order.retain(|&root| !holds(root));
        self.inline_layout.pending_order.retain(|&root| !holds(root));
        self.inline_layout
            .managed_by
            .retain(|&node, &mut owner| !holds(node) && !holds(owner));
        self.inline_layout
            .box_owner
            .retain(|&node, &mut owner| !holds(node) && !holds(owner));
        self.inline_layout.node_boxes.retain(|&node, _| !holds(node));
        self.inline_layout.fragments.retain(|&node, _| !holds(node));
        self.inline_layout
            .generated_fragments
            .retain(|&(owner, _), _| !holds(owner));
        self.inline_layout.formatted.remove_roots(&holds);
    }

    pub(crate) fn queue_layout_subtree(&mut self, root: u32) {
        self.pending_layout_structure.insert(root);
        self.structural_readers.children_changed(root);
    }

    /// Commands still write the logical tree in order. Derived child lists
    /// are reconciled from their final shape before styles and layout run.
    pub(crate) fn settle_layout_structure(&mut self) {
        if self.pending_layout_structure.is_empty() {
            return;
        }
        self.ensure_layout_nodes();
        let pending = std::mem::take(&mut self.pending_layout_structure);
        let roots: HashSet<_> = pending
            .into_iter()
            .map(|node| self.inline_layout.context_root(node).unwrap_or(node))
            .collect();
        let mut roots: Vec<_> = roots
            .iter()
            .copied()
            .filter(|&root| {
                let mut parent = self.view().parent(root);
                while let Some(node) = parent {
                    if roots.contains(&node) {
                        return false;
                    }
                    parent = self.view().parent(node);
                }
                true
            })
            .collect();
        roots.sort_unstable();
        for root in roots {
            self.retain_layout_subtree(root);
        }
        crate::systems::style::restyle_structural_readers(self);
    }

    pub(crate) fn ensure_layout_nodes(&mut self) {
        let root = self.root();
        let initial = self
            .view()
            .live_node(root)
            .is_some_and(|n| n.state().taffy_node.is_none());
        let mut cursor = 0u32;
        while let Some(idx) = self.next_live_index(cursor) {
            cursor = idx + 1;
            let needed = {
                let view = self.view();
                let Some(live) = view.live_node(idx) else {
                    continue;
                };
                if live.state().taffy_node.is_some() {
                    None
                } else {
                    let is_replaced = crate::systems::layout::replaced::is_replaced_node(view, idx);
                    let fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(live.style());
                    let top_layer = self.popups.is_open(idx);
                    let mut taffy_style = acacia_ui_layout::computed_to_taffy_for_element(live.style(), is_replaced);
                    crate::systems::layout::replaced::center_button_content(&live.node().tag, &mut taffy_style);
                    Some((taffy_style, fixed_cb, top_layer))
                }
            };
            if let Some((taffy_style, fixed_cb, top_layer)) = needed {
                #[cfg(any(test, feature = "test-support"))]
                crate::test_support::record(crate::test_support::Work::LayoutNode(idx));
                let taffy_id = self.layout_tree.add_node(taffy_style, idx);
                self.layout_tree
                    .set_establishes_fixed_containing_block(taffy_id, fixed_cb);
                self.layout_tree.set_top_layer(taffy_id, top_layer);
                if let Some(mut live) = self.live_node_mut(idx) {
                    live.state_mut().taffy_node = Some(taffy_id);
                }
            }
        }
        if initial {
            let root_taffy = self.view().live_node(root).and_then(|n| n.state().taffy_node).unwrap();
            self.layout_tree.set_root(root_taffy);
            self.pending_layout_structure.insert(root);
        }
    }

    /// Keep the arena and its measured boxes while reconciling one changed
    /// child list and the inline contexts that own it.
    fn retain_layout_subtree(&mut self, mut root: u32) {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Structure(root));
        if let Some(owner) = self
            .inline_layout
            .context_root(root)
            .or_else(|| self.inline_layout.box_owner.get(&root).copied())
        {
            root = owner;
        }
        while self.style(root).display == acacia_ui_style::Display::Contents {
            let Some(parent) = self.view().parent(root) else {
                break;
            };
            root = parent;
        }
        let mut nodes = HashSet::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            nodes.insert(node);
            stack.extend_from_slice(self.view().children(node));
        }
        let mut discovery = super::discovery_for(self, nodes.iter().copied());
        discover_subtree(self.view(), root, &mut discovery);
        let obsolete: Vec<_> = self
            .inline_layout
            .contexts
            .keys()
            .copied()
            .filter(|node| nodes.contains(node) && !discovery.roots.contains(node))
            .collect();
        for node in obsolete {
            self.inline_layout.pending_order.insert(node);
            super::install::discard_context(self, node);
            let context = self.inline_layout.contexts.remove(&node).unwrap();
            self.layout_tree.set_children(context.taffy_node, &[]);
            self.inline_layout.retired_contexts.insert(node, context);
            if let Some(split) = self.inline_layout.splits.remove(&node) {
                retire_split_contexts(
                    &mut self.layout_tree,
                    &mut self.inline_layout.retired_splits,
                    node,
                    split.extra_contexts,
                );
            }
        }
        let split_obsolete: Vec<_> = self
            .inline_layout
            .splits
            .keys()
            .copied()
            .filter(|node| nodes.contains(node) && !discovery.splits.contains_key(node))
            .collect();
        for node in split_obsolete {
            super::install::discard_context(self, node);
            if let Some(split) = self.inline_layout.splits.remove(&node) {
                retire_split_contexts(
                    &mut self.layout_tree,
                    &mut self.inline_layout.retired_splits,
                    node,
                    split.extra_contexts,
                );
            }
        }
        for &node in &discovery.roots {
            if !self.inline_layout.contexts.contains_key(&node) {
                super::install::discard_context(self, node);
                let context = self
                    .inline_layout
                    .retired_contexts
                    .remove(&node)
                    .unwrap_or_else(|| context_box(&mut self.layout_tree, node));
                self.inline_layout.contexts.insert(node, context);
                self.inline_layout.pending_order.insert(node);
            } else if self.inline_layout.contexts[&node].depth != super::node_depth(self.view(), node) {
                self.inline_layout.pending_order.insert(node);
            }
            self.inline_layout.invalidate_inputs(node);
        }
        for (node, plan) in discovery.splits {
            let mut pool = self
                .inline_layout
                .splits
                .remove(&node)
                .map(|old| old.extra_contexts)
                .or_else(|| self.inline_layout.retired_splits.remove(&node))
                .unwrap_or_default();
            let needed = plan.run_children.len().saturating_sub(1);
            let mut extra_contexts = Vec::with_capacity(needed);
            for _ in 0..needed {
                extra_contexts.push(pool.pop().unwrap_or_else(|| context_box(&mut self.layout_tree, node)));
            }
            retire_split_contexts(
                &mut self.layout_tree,
                &mut self.inline_layout.retired_splits,
                node,
                pool,
            );
            let old_runs = self
                .inline_layout
                .installed
                .keys()
                .filter(|&&(r, idx)| r == node && idx >= plan.run_children.len())
                .copied()
                .collect::<Vec<_>>();
            if !old_runs.is_empty() || self.inline_layout.installed.contains_key(&(node, 0)) {
                super::install::discard_context(self, node);
            }
            self.inline_layout.splits.insert(
                node,
                crate::canvas_state::SplitBlockRuns {
                    slots: plan.slots,
                    run_children: plan.run_children,
                    box_runs: plan.box_runs,
                    extra_contexts,
                },
            );
        }
        self.inline_layout
            .managed_by
            .retain(|node, owner| !nodes.contains(node) && !nodes.contains(owner));
        self.inline_layout
            .box_owner
            .retain(|node, owner| (*node == root || !nodes.contains(node)) && !nodes.contains(owner));
        self.inline_layout.managed_by.extend(discovery.managed_by);
        self.inline_layout.box_owner.extend(discovery.box_owner);
        for &node in &nodes {
            if !self.inline_layout.manages(node)
                && self
                    .view()
                    .live_node(node)
                    .is_some_and(|n| n.state().taffy_node.is_some())
            {
                crate::systems::layout::replaced::sync_node_taffy_style(self, node);
            }
        }
        for &node in &nodes {
            if self.inline_layout.formats(node) {
                let owner_in_flex_grid =
                    crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(self.view(), node);
                for slot in acacia_ui_style::PseudoElement::BOXES {
                    let migrate = self.generated.get(node, slot).and_then(|boxed| {
                        crate::systems::geometry::stacking::pseudo_fits_inline_text_only(
                            &boxed.computed_style,
                            owner_in_flex_grid,
                        )
                        .then(|| boxed.computed_style.clone())
                    });
                    if let Some(style) = migrate {
                        if let Some(mut live) = self.live_node_mut(node) {
                            live.reconcile_generated_box(slot, None);
                        }
                        self.inline_layout.inline_pseudos.insert((node, slot), style);
                        self.inline_layout.invalidate_inputs(node);
                    }
                }
            } else {
                for slot in acacia_ui_style::PseudoElement::BOXES {
                    if self.inline_layout.inline_pseudos.remove(&(node, slot)).is_some()
                        && let Some(mut live) = self.live_node_mut(node)
                    {
                        live.mark_local(acacia_ui_layout::DirtyFlags::STYLE_DIRTY);
                    }
                }
            }
        }

        let mut lists = HashMap::new();
        for &node in &nodes {
            let mut children = Vec::new();
            if self.style(node).display == acacia_ui_style::Display::Contents {
                if self.inline_layout.contexts.contains_key(&node) {
                    insert_context_run_children(self, node, &mut lists);
                }
                if let Some(taffy_node) = self.view().live_node(node).and_then(|n| n.state().taffy_node) {
                    lists.insert(taffy_node, Vec::new());
                }
                continue;
            }
            if let Some(split) = self.inline_layout.splits.get(&node) {
                for slot in &split.slots {
                    match *slot {
                        crate::canvas_state::BlockChildSlot::Node(child) => {
                            append_flat_taffy_children(self, &[child], &mut children);
                        }
                        crate::canvas_state::BlockChildSlot::InlineRun(run_idx) => {
                            children.push(self.inline_layout.context_at(node, run_idx).taffy_node);
                        }
                    }
                }
                insert_context_run_children(self, node, &mut lists);
            } else if self.inline_layout.contexts.contains_key(&node) {
                children.push(self.inline_layout.context_at(node, 0).taffy_node);
                insert_context_run_children(self, node, &mut lists);
            } else if !self.inline_layout.manages(node) {
                append_flat_taffy_children(self, self.view().children(node), &mut children);
            }
            let mut children = crate::systems::layout::anonymous_tables::wrap(self, node, children, &mut lists);
            bracket_non_inline_generated(self, node, &mut children);
            let taffy_node = self.view().live_node(node).and_then(|n| n.state().taffy_node).unwrap();
            lists.insert(taffy_node, children);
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
            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record(crate::test_support::Work::Children(
                self.layout_tree.node_data(parent).dom_index,
            ));
            self.layout_tree.set_children(parent, &children);
        }
    }
}

fn retire_split_contexts(
    layout_tree: &mut acacia_ui_layout::LayoutTree,
    retired: &mut HashMap<u32, Vec<crate::canvas_state::InlineContextState>>,
    node: u32,
    mut extra: Vec<crate::canvas_state::InlineContextState>,
) {
    if extra.is_empty() {
        return;
    }
    for ctx in &extra {
        layout_tree.set_children(ctx.taffy_node, &[]);
    }
    retired.entry(node).or_default().append(&mut extra);
}

fn insert_context_run_children(
    state: &MountedUIInstance,
    root: u32,
    lists: &mut HashMap<taffy::NodeId, Vec<taffy::NodeId>>,
) {
    let run_count = state.inline_layout.run_count(root);
    for run_index in 0..run_count {
        let context_taffy = state.inline_layout.context_at(root, run_index).taffy_node;
        lists.insert(context_taffy, context_box_children_for_run(state, root, run_index));
    }
}

fn bracket_non_inline_generated(state: &MountedUIInstance, owner: u32, children: &mut Vec<taffy::NodeId>) {
    let in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(state.view(), owner);
    let formats = state.inline_layout.formats(owner);
    if let Some(before) = state.generated.get(owner, acacia_ui_style::PseudoElement::Before)
        && !(formats && super::pseudo_is_inline_atomic(&before.computed_style, in_flex_grid))
    {
        children.insert(0, before.taffy_node);
    }
    if let Some(after) = state.generated.get(owner, acacia_ui_style::PseudoElement::After)
        && !(formats && super::pseudo_is_inline_atomic(&after.computed_style, in_flex_grid))
    {
        children.push(after.taffy_node);
    }
}

fn context_box_children_for_run(state: &MountedUIInstance, root: u32, run_index: usize) -> Vec<taffy::NodeId> {
    let split = state.inline_layout.splits.get(&root);
    let mut boxes: Vec<_> = state
        .inline_layout
        .box_owner
        .iter()
        .filter_map(|(&child, &owner)| {
            (owner == root && split.is_none_or(|split| split.box_runs.get(&child).copied() == Some(run_index)))
                .then_some(child)
        })
        .collect();
    // Inline box order follows the DOM, including nested spans.
    boxes.sort_by_key(|&child| source_position(state, root, child));
    let mut out: Vec<taffy::NodeId> = boxes
        .into_iter()
        .filter_map(|child| state.view().live_node(child).and_then(|n| n.state().taffy_node))
        .collect();
    let in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(state.view(), root);
    let prepend_before = split.map_or(run_index == 0, |split| {
        run_index == 0 && split.slots.first() == Some(&crate::canvas_state::BlockChildSlot::InlineRun(0))
    });
    let append_after = split.map_or(run_index == 0, |split| {
        run_index + 1 == split.run_children.len()
            && split.slots.last() == Some(&crate::canvas_state::BlockChildSlot::InlineRun(run_index))
    });
    if prepend_before
        && let Some(before) = state.generated.get(root, acacia_ui_style::PseudoElement::Before)
        && super::pseudo_is_inline_atomic(&before.computed_style, in_flex_grid)
    {
        out.insert(0, before.taffy_node);
    }
    if append_after
        && let Some(after) = state.generated.get(root, acacia_ui_style::PseudoElement::After)
        && super::pseudo_is_inline_atomic(&after.computed_style, in_flex_grid)
    {
        out.push(after.taffy_node);
    }
    out
}

pub(crate) fn append_flat_taffy_children(
    state: &MountedUIInstance,
    ordered_children: &[u32],
    out: &mut Vec<taffy::NodeId>,
) {
    let view = state.view();
    for &child in ordered_children {
        if state.inline_layout.manages(child) || state.inline_layout.box_owner.contains_key(&child) {
            continue;
        }
        let Some(live) = view.live_node(child) else {
            continue;
        };
        if live.style().display == acacia_ui_style::Display::Contents {
            if let Some(before) = state.generated.get(child, acacia_ui_style::PseudoElement::Before) {
                out.push(before.taffy_node);
            }
            if let Some(context) = state.inline_layout.contexts.get(&child) {
                out.push(context.taffy_node);
            } else {
                let grand = view.visual_children(child);
                append_flat_taffy_children(state, grand, out);
            }
            if let Some(after) = state.generated.get(child, acacia_ui_style::PseudoElement::After) {
                out.push(after.taffy_node);
            }
        } else if let Some(taffy) = live.state().taffy_node {
            out.push(taffy);
        }
    }
}

fn source_position(state: &MountedUIInstance, root: u32, target: u32) -> Vec<usize> {
    let view = state.view();
    let mut node = target;
    let mut position = Vec::new();
    while node != root {
        let Some(parent) = view.parent(node) else {
            break;
        };
        position.push(view.children(parent).iter().position(|&child| child == node).unwrap());
        node = parent;
    }
    position.reverse();
    position
}
