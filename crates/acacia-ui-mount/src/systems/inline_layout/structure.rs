use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;

use crate::canvas_state::InlineLayoutState;
use crate::components::UILayoutState;
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order, ui_parent};
use crate::mounted::MountedUIInstance;
use crate::mounted::generated::GeneratedBoxes;

use super::{context_box, discover_subtree};

impl MountedUIInstance {
    /// Drop all inline-formatting contexts, splits, caches, and fragments owned
    /// by nodes matching `holds`, removing their anonymous layout nodes.
    pub(crate) fn drop_inline_nodes(&mut self, world: &mut World, holds: impl Fn(Entity) -> bool) {
        let installed_roots: Vec<Entity> = self
            .inline_layout
            .installed
            .keys()
            .map(|&(root, _)| root)
            .filter(|&root| holds(root))
            .collect();
        for root in installed_roots {
            super::install::discard_context(world, self, root);
        }

        let ctx_roots: Vec<Entity> = self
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

        let retired_roots: Vec<Entity> = self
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

        let split_roots: Vec<Entity> = self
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

        let retired_split_roots: Vec<Entity> = self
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

    pub(crate) fn queue_layout_subtree(&mut self, root: Entity) {
        self.pending_layout_structure.insert(root);
        self.structural_readers.children_changed(root);
    }

    pub(crate) fn settle_layout_structure(&mut self, world: &mut World) {
        if self.pending_layout_structure.is_empty() {
            return;
        }
        self.ensure_layout_nodes(world);
        let pending = std::mem::take(&mut self.pending_layout_structure);
        let doc_root = self.root();
        let roots: HashSet<Entity> = pending
            .into_iter()
            .filter(|&node| world.is_alive(node))
            .map(|node| self.inline_layout.context_root(node).unwrap_or(node))
            .collect();
        let mut roots: Vec<Entity> = roots
            .iter()
            .copied()
            .filter(|&root| {
                let mut parent = ui_parent(world, doc_root, root);
                while let Some(node) = parent {
                    if roots.contains(&node) {
                        return false;
                    }
                    parent = ui_parent(world, doc_root, node);
                }
                true
            })
            .collect();
        roots.sort_unstable();
        for root in roots {
            self.retain_layout_subtree(world, root);
        }
        crate::systems::style::restyle_structural_readers(world, self);
    }

    pub(crate) fn ensure_layout_nodes(&mut self, world: &mut World) {
        let root = self.root();
        let initial = world.get::<UILayoutState>(root).is_some_and(|l| l.taffy_node.is_none());
        let nodes = collect_pre_order(world, root);
        let needed: Vec<(Entity, acacia_ui_layout::LayoutStyle, bool, bool)> = {
            let views = UIWorldViews::new(world);
            let view = views.tree(self);
            nodes
                .into_iter()
                .filter_map(|idx| {
                    let layout = view.layout_component(idx)?;
                    if layout.taffy_node.is_some() {
                        return None;
                    }
                    let is_replaced = crate::systems::layout::replaced::is_replaced_node(view, idx);
                    let style = view.style(idx);
                    let fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(style);
                    let top_layer = self.popups.is_open(idx);
                    let mut taffy_style = acacia_ui_layout::computed_to_taffy_for_element(style, is_replaced);
                    crate::systems::layout::replaced::center_button_content(view.tag(idx), &mut taffy_style);
                    Some((idx, taffy_style, fixed_cb, top_layer))
                })
                .collect()
        };
        let mut assigned = Vec::with_capacity(needed.len());
        for (idx, taffy_style, fixed_cb, top_layer) in needed {
            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record(crate::test_support::Work::LayoutNode(idx));
            let taffy_id = self.layout_tree.add_node(taffy_style, idx);
            self.layout_tree
                .set_establishes_fixed_containing_block(taffy_id, fixed_cb);
            self.layout_tree.set_top_layer(taffy_id, top_layer);
            assigned.push((idx, taffy_id));
        }
        if !assigned.is_empty() {
            let mut layouts = world.component_view_mut::<UILayoutState>();
            for (idx, taffy_id) in assigned {
                if let Some(layout) = layouts.get_mut(idx) {
                    layout.taffy_node = Some(taffy_id);
                }
            }
        }
        if initial && let Some(root_taffy) = world.get::<UILayoutState>(root).and_then(|l| l.taffy_node) {
            self.layout_tree.set_root(root_taffy);
            self.pending_layout_structure.insert(root);
        }
    }

    fn retain_layout_subtree(&mut self, world: &mut World, mut root: Entity) {
        if !world.is_alive(root) {
            return;
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Structure(root));
        if let Some(owner) = self
            .inline_layout
            .context_root(root)
            .or_else(|| self.inline_layout.box_owner.get(&root).copied())
        {
            root = owner;
        }
        let doc_root = self.root();
        while self
            .try_style(world, root)
            .is_some_and(|s| s.display == acacia_ui_style::Display::Contents)
        {
            let Some(parent) = ui_parent(world, doc_root, root) else {
                break;
            };
            root = parent;
        }
        let nodes: HashSet<Entity> = collect_pre_order(world, root).into_iter().collect();
        let discovery = {
            let views = UIWorldViews::new(world);
            let view = views.tree(self);
            let mut discovery = super::discovery_for(view, self, nodes.iter().copied());
            discover_subtree(view, root, &mut discovery);
            discovery
        };
        let obsolete: Vec<Entity> = self
            .inline_layout
            .contexts
            .keys()
            .copied()
            .filter(|node| nodes.contains(node) && !discovery.roots.contains(node))
            .collect();
        for node in obsolete {
            self.inline_layout.pending_order.insert(node);
            super::install::discard_context(world, self, node);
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
        let split_obsolete: Vec<Entity> = self
            .inline_layout
            .splits
            .keys()
            .copied()
            .filter(|node| nodes.contains(node) && !discovery.splits.contains_key(node))
            .collect();
        for node in split_obsolete {
            super::install::discard_context(world, self, node);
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
                super::install::discard_context(world, self, node);
                let context = self
                    .inline_layout
                    .retired_contexts
                    .remove(&node)
                    .unwrap_or_else(|| context_box(&mut self.layout_tree, node));
                self.inline_layout.contexts.insert(node, context);
                self.inline_layout.pending_order.insert(node);
            } else {
                let current_depth = {
                    let views = UIWorldViews::new(world);
                    super::node_depth(views.tree(self), node)
                };
                if self.inline_layout.contexts[&node].depth != current_depth {
                    self.inline_layout.pending_order.insert(node);
                }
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
                super::install::discard_context(world, self, node);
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
                && world.get::<UILayoutState>(node).is_some_and(|l| l.taffy_node.is_some())
            {
                crate::systems::layout::replaced::sync_node_taffy_style(world, self, node);
            }
        }
        for &node in &nodes {
            if self.inline_layout.formats(node) {
                let owner_in_flex_grid = {
                    let views = UIWorldViews::new(world);
                    crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(views.tree(self), node)
                };
                for slot in acacia_ui_style::PseudoElement::BOXES {
                    let migrate = self.generated.get(node, slot).and_then(|boxed| {
                        crate::systems::geometry::stacking::pseudo_fits_inline_text_only(
                            &boxed.computed_style,
                            owner_in_flex_grid,
                        )
                        .then(|| boxed.computed_style.clone())
                    });
                    if let Some(style) = migrate {
                        self.reconcile_generated_box(world, node, slot, None);
                        self.inline_layout.inline_pseudos.insert((node, slot), style);
                        self.inline_layout.invalidate_inputs(node);
                    }
                }
            } else {
                for slot in acacia_ui_style::PseudoElement::BOXES {
                    if self.inline_layout.inline_pseudos.remove(&(node, slot)).is_some() {
                        self.mark_local(world, node, DirtyFlags::STYLE_DIRTY);
                    }
                }
            }
        }

        let mut lists = HashMap::new();
        for &node in &nodes {
            let mut children = Vec::new();
            let (is_contents, taffy_node, dom_children) = {
                let views = UIWorldViews::new(world);
                let view = views.tree(self);
                let is_contents = view.style(node).display == acacia_ui_style::Display::Contents;
                let taffy_node = view.taffy_node(node);
                if is_contents {
                    if self.inline_layout.contexts.contains_key(&node) {
                        insert_context_run_children(view, self, node, &mut lists);
                    }
                    if let Some(taffy_node) = taffy_node {
                        lists.insert(taffy_node, Vec::new());
                    }
                    (true, taffy_node, Vec::<Entity>::new())
                } else {
                    if let Some(split) = self.inline_layout.splits.get(&node) {
                        for slot in &split.slots {
                            match *slot {
                                crate::canvas_state::BlockChildSlot::Node(child) => {
                                    append_flat_taffy_children(
                                        view,
                                        &self.inline_layout,
                                        &self.generated,
                                        &[child],
                                        &mut children,
                                    );
                                }
                                crate::canvas_state::BlockChildSlot::InlineRun(run_idx) => {
                                    children.push(self.inline_layout.context_at(node, run_idx).taffy_node);
                                }
                            }
                        }
                        insert_context_run_children(view, self, node, &mut lists);
                    } else if self.inline_layout.contexts.contains_key(&node) {
                        children.push(self.inline_layout.context_at(node, 0).taffy_node);
                        insert_context_run_children(view, self, node, &mut lists);
                    } else if !self.inline_layout.manages(node) {
                        append_flat_taffy_children(
                            view,
                            &self.inline_layout,
                            &self.generated,
                            view.children(node),
                            &mut children,
                        );
                    }
                    (false, taffy_node, Vec::new())
                }
            };
            let _ = dom_children;
            if is_contents {
                continue;
            }
            let mut children = crate::systems::layout::anonymous_tables::wrap(world, self, node, children, &mut lists);
            {
                let views = UIWorldViews::new(world);
                bracket_non_inline_generated(views.tree(self), self, node, &mut children);
            }
            if let Some(taffy_node) = taffy_node {
                lists.insert(taffy_node, children);
            }
        }
        let changed: Vec<_> = lists
            .into_iter()
            .filter(|(parent, children)| self.layout_tree.children(*parent) != *children)
            .collect();
        for (parent, _) in &changed {
            self.layout_tree.set_children(*parent, &[]);
        }
        for (parent, children) in changed {
            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record(crate::test_support::Work::Children(
                self.layout_tree.node_data(parent).entity,
            ));
            self.layout_tree.set_children(parent, &children);
        }
    }
}

fn retire_split_contexts(
    layout_tree: &mut acacia_ui_layout::LayoutTree,
    retired: &mut HashMap<Entity, Vec<crate::canvas_state::InlineContextState>>,
    node: Entity,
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
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    root: Entity,
    lists: &mut HashMap<taffy::NodeId, Vec<taffy::NodeId>>,
) {
    let run_count = state.inline_layout.run_count(root);
    for run_index in 0..run_count {
        let context_taffy = state.inline_layout.context_at(root, run_index).taffy_node;
        lists.insert(
            context_taffy,
            context_box_children_for_run(view, state, root, run_index),
        );
    }
}

fn bracket_non_inline_generated(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    owner: Entity,
    children: &mut Vec<taffy::NodeId>,
) {
    let in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(view, owner);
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

fn context_box_children_for_run(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    root: Entity,
    run_index: usize,
) -> Vec<taffy::NodeId> {
    let split = state.inline_layout.splits.get(&root);
    let mut boxes: Vec<Entity> = state
        .inline_layout
        .box_owner
        .iter()
        .filter_map(|(&child, &owner)| {
            (owner == root && split.is_none_or(|split| split.box_runs.get(&child).copied() == Some(run_index)))
                .then_some(child)
        })
        .collect();
    boxes.sort_by_key(|&child| source_position(view, root, child));
    let mut out: Vec<taffy::NodeId> = boxes.into_iter().filter_map(|child| view.taffy_node(child)).collect();
    let in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(view, root);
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
    view: UITreeView<'_, '_>,
    inline_layout: &InlineLayoutState,
    generated: &GeneratedBoxes,
    ordered_children: &[Entity],
    out: &mut Vec<taffy::NodeId>,
) {
    for &child in ordered_children {
        if inline_layout.manages(child) || inline_layout.box_owner.contains_key(&child) {
            continue;
        }
        let Some(style) = view.try_style(child) else {
            continue;
        };
        if style.display == acacia_ui_style::Display::Contents {
            if let Some(before) = generated.get(child, acacia_ui_style::PseudoElement::Before) {
                out.push(before.taffy_node);
            }
            if let Some(context) = inline_layout.contexts.get(&child) {
                out.push(context.taffy_node);
            } else {
                let grand = view.visual_children(child);
                append_flat_taffy_children(view, inline_layout, generated, grand, out);
            }
            if let Some(after) = generated.get(child, acacia_ui_style::PseudoElement::After) {
                out.push(after.taffy_node);
            }
        } else if let Some(taffy) = view.taffy_node(child) {
            out.push(taffy);
        }
    }
}

fn source_position(view: UITreeView<'_, '_>, root: Entity, target: Entity) -> Vec<usize> {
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
