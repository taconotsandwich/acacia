use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::{InlineContext, InlineLayoutDelegate, InlineOutput, InlineWidth, LayoutTree};
use acacia_ui_style::{Display, Float, Position};

use crate::canvas_state::{BlockChildSlot, InlineContextState, InlineLayoutState, SplitBlockRuns};
use crate::components::UILayoutState;
use crate::ecs_dom::{UITreeView, UIWorldViews, ui_children};
use crate::mounted::MountedUIInstance;

mod bidi;
pub(crate) mod cache;
mod collect;
mod edges;
mod format;
pub(in crate::systems) mod geometry;
mod inputs;
mod install;
mod lines;
mod pieces;
mod reorder;
pub(crate) mod structure;
mod whitespace;
mod wrapping;

pub(crate) use cache::FormatCache;
use format::InlineItem;
pub(crate) use inputs::style_changed;
pub(crate) use install::InstalledContext;

pub(crate) fn build_inline_layout_state(view: UITreeView<'_, '_>, layout_tree: &mut LayoutTree) -> InlineLayoutState {
    let mut discovery = Discovery::default();
    discover_subtree(view, view.root(), &mut discovery);

    let mut roots: Vec<Entity> = discovery.roots.iter().copied().collect();
    roots.sort_unstable();
    let mut contexts = HashMap::with_capacity(roots.len());
    let mut splits = HashMap::new();
    for root in roots {
        let context = context_box(layout_tree, root);
        if let Some(plan) = discovery.splits.get(&root) {
            let mut extra_contexts = Vec::with_capacity(plan.run_children.len().saturating_sub(1));
            for _ in 1..plan.run_children.len() {
                extra_contexts.push(context_box(layout_tree, root));
            }
            if let Some(parent) = view.taffy_node(root) {
                for slot in &plan.slots {
                    match *slot {
                        BlockChildSlot::Node(child) => {
                            if let Some(taffy) = view.taffy_node(child) {
                                layout_tree.add_child(parent, taffy);
                            }
                        }
                        BlockChildSlot::InlineRun(0) => layout_tree.add_child(parent, context.taffy_node),
                        BlockChildSlot::InlineRun(k) => {
                            layout_tree.add_child(parent, extra_contexts[k - 1].taffy_node);
                        }
                    }
                }
            }
            splits.insert(
                root,
                SplitBlockRuns {
                    slots: plan.slots.clone(),
                    run_children: plan.run_children.clone(),
                    box_runs: plan.box_runs.clone(),
                    extra_contexts,
                },
            );
        } else if let Some(parent) = view.taffy_node(root) {
            layout_tree.add_child(parent, context.taffy_node);
        }
        contexts.insert(root, context);
    }

    let mut boxes: Vec<(Entity, Entity)> = discovery.box_owner.iter().map(|(node, root)| (*node, *root)).collect();
    boxes.sort_unstable();
    for (node, root) in boxes {
        let run_idx = splits
            .get(&root)
            .and_then(|split| split.box_runs.get(&node).copied())
            .unwrap_or(0);
        let target_taffy = if run_idx == 0 {
            contexts.get(&root).map(|state| state.taffy_node)
        } else {
            splits
                .get(&root)
                .and_then(|split| split.extra_contexts.get(run_idx - 1))
                .map(|state| state.taffy_node)
        };
        if let (Some(context), Some(child)) = (target_taffy, view.taffy_node(node)) {
            layout_tree.add_child(context, child);
        }
    }

    for parent in view.pre_order() {
        if discovery.splits.contains_key(&parent) {
            continue;
        }
        let Some(parent_taffy) = view.taffy_node(parent) else {
            continue;
        };
        for &child in view.children(parent) {
            if discovery.managed_by.contains_key(&child)
                || discovery.box_owner.contains_key(&child)
                || discovery.roots.contains(&parent)
            {
                continue;
            }
            if let Some(child_taffy) = view.taffy_node(child) {
                layout_tree.add_child(parent_taffy, child_taffy);
            }
        }
    }

    InlineLayoutState {
        contexts,
        retired_contexts: HashMap::new(),
        splits,
        retired_splits: HashMap::new(),
        inline_pseudos: HashMap::new(),
        pending_contents_structure: false,
        order: Vec::new(),
        pending_order: discovery.roots,
        managed_by: discovery.managed_by,
        box_owner: discovery.box_owner,
        node_boxes: HashMap::new(),
        fragments: HashMap::new(),
        generated_fragments: HashMap::new(),
        formatted: FormatCache::default(),
        installed: HashMap::new(),
        relayout: HashSet::new(),
    }
}

pub(crate) fn stage_context(world: &World, state: &mut MountedUIInstance, element: Entity) {
    if world
        .get::<UILayoutState>(element)
        .is_some_and(|l| l.taffy_node.is_some())
        && ui_children(world, element).is_empty()
    {
        let context = state
            .inline_layout
            .retired_contexts
            .remove(&element)
            .unwrap_or_else(|| context_box(&mut state.layout_tree, element));
        state.inline_layout.contexts.insert(element, context);
        state.inline_layout.invalidate_inputs(element);
        state.inline_layout.pending_order.insert(element);
    }
}

fn context_box(layout_tree: &mut LayoutTree, root: Entity) -> InlineContextState {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::LayoutNode(root));
    let style = taffy::Style {
        display: taffy::Display::Block,
        ..taffy::Style::default()
    };
    let taffy_node = layout_tree.add_anonymous_node(style, root);
    layout_tree.set_inline_context(taffy_node, true);
    InlineContextState {
        taffy_node,
        input_revision: 0,
        depth: 0,
    }
}

pub(super) fn prepare_inline_layout(world: &World, state: &mut MountedUIInstance) {
    inputs::refresh_order(world, state);
    for root in std::mem::take(&mut state.inline_layout.relayout) {
        if !state.inline_layout.contexts.contains_key(&root) {
            continue;
        }
        for run_index in 0..state.inline_layout.run_count(root) {
            let node = state.inline_layout.context_at(root, run_index).taffy_node;
            state
                .layout_tree
                .mark_dirty(node, acacia_ui_layout::DirtyFlags::LAYOUT_DIRTY);
        }
    }
    let hidden_nodes: Vec<taffy::NodeId> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        view.pre_order()
            .filter_map(|index| {
                let hidden = state.inline_layout.manages(index)
                    || (view.is_text(index) && !whitespace::text_contributes(view, index));
                hidden.then(|| view.taffy_node(index)).flatten()
            })
            .collect()
    };
    for taffy_node in hidden_nodes {
        let style = taffy::Style {
            display: taffy::Display::None,
            ..taffy::Style::default()
        };
        state.layout_tree.set_style(taffy_node, style);
    }
}

pub(super) struct CanvasInline<'a> {
    pub(super) views: UIWorldViews<'a>,
    pub(super) state: &'a mut MountedUIInstance,
    pub(super) font_system: Option<&'a mut acacia_text::FontSystem>,
}

impl InlineLayoutDelegate for CanvasInline<'_> {
    fn measure(
        &mut self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<taffy::AvailableSpace>,
        node: taffy::NodeId,
        data: Option<&mut acacia_ui_layout::UINodeData>,
        _style: &taffy::Style,
    ) -> taffy::Size<f32> {
        let view = self.views.tree_parts(
            self.state.root(),
            &self.state.visual_order,
            &self.state.popups,
            &self.state.font_metrics,
            self.state.device_ratio,
        );
        super::layout::measure_text_node(
            view,
            &self.state.generated,
            &mut self.state.measure_cache,
            &mut self.state.measure_uses,
            self.font_system.as_deref_mut(),
            known,
            available,
            node,
            data,
        )
    }

    fn layout_inline(&mut self, context: &mut InlineContext<'_, '_, '_>) -> InlineOutput {
        let root = context.entity();
        let Some(run_index) = self.state.inline_layout.run_of(root, context.node()) else {
            return InlineOutput::default();
        };
        if self.font_system.is_none() {
            self.state.inline_layout.relayout.insert(root);
            return InlineOutput::default();
        }
        let width = context.width();
        let line_width = width.line_width();
        let mut items = collect::collect_context_run(self.views.tree(self.state), self.state, root, run_index);
        for item in &mut items {
            let InlineItem::Box {
                node,
                pseudo,
                size,
                baseline,
                ..
            } = item
            else {
                continue;
            };
            let Some(taffy_node) = (match *pseudo {
                Some(slot) => self.state.generated.get(*node, slot).map(|boxed| boxed.taffy_node),
                None => self.views.tree(self.state).taffy_node(*node),
            }) else {
                continue;
            };
            let laid_out = context.layout_atomic(self, taffy_node, line_width);
            *size = laid_out.size;
            *baseline = edges::atomic_baseline(&laid_out);
        }
        let slot = match (width, context.performs_layout()) {
            (_, true) => cache::Slot::LaidOut,
            (InlineWidth::MaxContent, false) => cache::Slot::MaxContent,
            _ => cache::Slot::Measured,
        };
        let slack = match width {
            InlineWidth::Definite(_) if !context.beside_floats() => {
                let view = self.views.tree(self.state);
                cache::break_width(view, self.state, root, run_index, line_width, &items) - line_width
            }
            _ => 0.0,
        };
        let floats = |y: f32, height: f32| context.float_band(y, height);
        let space = format::LineSpace {
            width: line_width,
            slack,
            container_height: context.containing_block().height.unwrap_or(f32::INFINITY),
            floats: context.beside_floats().then_some(&floats as format::FloatBands<'_>),
        };
        let boxes: Vec<(Entity, Option<acacia_ui_style::PseudoElement>, taffy::NodeId)> = if context.performs_layout() {
            items
                .iter()
                .filter_map(|item| match item {
                    InlineItem::Box { node, pseudo, .. } => {
                        let taffy_node = match *pseudo {
                            Some(slot) => self.state.generated.get(*node, slot).map(|boxed| boxed.taffy_node),
                            None => self.views.tree(self.state).taffy_node(*node),
                        }?;
                        Some((*node, *pseudo, taffy_node))
                    }
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        };
        let font_system = self.font_system.as_deref_mut().expect("checked above");
        let entry = cache::formatted(
            &self.views,
            self.state,
            root,
            run_index,
            slot,
            space,
            items,
            font_system,
        );
        let formatted = &entry.formatted;
        for (node, pseudo, taffy_node) in boxes {
            let rect = match pseudo {
                Some(slot) => formatted.generated_boxes.get(&(node, slot)),
                None => formatted.node_boxes.get(&node),
            };
            if let Some(rect) = rect {
                context.place_atomic(taffy_node, [rect.x, rect.y], [rect.width, rect.height]);
            }
        }
        let [lines_width, lines_height] = formatted.intrinsic_size;
        InlineOutput {
            width: lines_width,
            height: lines_height,
            first_baseline: formatted.first_baseline,
            last_baseline: formatted.last_baseline,
        }
    }
}

pub(super) fn install_inline_layout(world: &mut World, state: &mut MountedUIInstance) {
    let roots = std::mem::take(&mut state.inline_layout.order);
    let hidden_roots: Vec<bool> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        roots.iter().map(|&root| hidden(view, root)).collect()
    };
    let mut contexts = Vec::new();
    for (&root, hidden) in roots.iter().zip(hidden_roots) {
        if hidden {
            install::discard_context(world, state, root);
            continue;
        }
        for run_index in 0..state.inline_layout.run_count(root) {
            let context_node = state.inline_layout.context_at(root, run_index).taffy_node;
            let context_layout = state.layout_tree.layout(context_node);
            let Some(entry) = state.inline_layout.formatted.laid_out(root, run_index) else {
                continue;
            };
            let revision = entry.revision;
            if !install::is_current(state, root, run_index, revision, context_layout) {
                contexts.push(install::OutdatedContext {
                    root,
                    run_index,
                    revision,
                    layout: context_layout,
                    formatted: entry.formatted.clone(),
                });
            }
        }
    }
    install::install_contexts(world, state, contexts);
    state.inline_layout.order = roots;
}

fn hidden(view: UITreeView<'_, '_>, node: Entity) -> bool {
    let mut ancestor = Some(node);
    while let Some(node) = ancestor {
        if view.try_style(node).is_none_or(|s| s.display == Display::None) {
            return true;
        }
        ancestor = view.parent(node);
    }
    false
}

#[derive(Default)]
pub(super) struct SplitPlan {
    pub(super) slots: Vec<BlockChildSlot>,
    pub(super) run_children: Vec<Vec<Entity>>,
    pub(super) box_runs: HashMap<Entity, usize>,
}

#[derive(Default)]
struct Discovery {
    roots: HashSet<Entity>,
    splits: HashMap<Entity, SplitPlan>,
    managed_by: HashMap<Entity, Entity>,
    box_owner: HashMap<Entity, Entity>,
    boxed_generated: HashSet<Entity>,
    inline_atomic_generated: HashSet<Entity>,
    unresolved: HashSet<Entity>,
}

fn discovery_for(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    nodes: impl IntoIterator<Item = Entity>,
) -> Discovery {
    let mut discovery = Discovery::default();
    for node in nodes {
        let owner_in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(view, node);
        for slot in acacia_ui_style::PseudoElement::BOXES {
            let Some(generated) = state.generated.get(node, slot) else {
                continue;
            };
            if crate::systems::geometry::stacking::pseudo_fits_inline_text_only(
                &generated.computed_style,
                owner_in_flex_grid,
            ) {
                continue;
            }
            if pseudo_is_inline_atomic(&generated.computed_style, owner_in_flex_grid) {
                discovery.inline_atomic_generated.insert(node);
            } else {
                discovery.boxed_generated.insert(node);
            }
        }
        if view.dirty(node).contains(acacia_ui_layout::DirtyFlags::STYLE_DIRTY)
            && !state.inline_layout.contexts.contains_key(&node)
        {
            discovery.unresolved.insert(node);
        }
    }
    discovery
}

pub(super) fn queue_moved_ownership(world: &World, state: &mut MountedUIInstance, resolved: &[Entity]) -> bool {
    let moved: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let candidates: BTreeSet<Entity> = resolved
            .iter()
            .flat_map(|&node| {
                [
                    Some(node),
                    view.parent(node),
                    inputs::nearest_layout_ancestor(view, node),
                    state.inline_layout.context_root(node),
                ]
            })
            .flatten()
            .collect();
        candidates
            .into_iter()
            .filter(|&node| ownership_moved(view, state, node))
            .collect()
    };
    state.pending_layout_structure.extend(&moved);
    let contents_moved = std::mem::take(&mut state.inline_layout.pending_contents_structure);
    !moved.is_empty() || contents_moved
}

fn ownership_moved(view: UITreeView<'_, '_>, state: &MountedUIInstance, node: Entity) -> bool {
    if view.is_text(node) {
        return false;
    }
    if state.inline_layout.manages(node) {
        return attached(view, node) && !should_manage(view, node);
    }
    if state.inline_layout.box_owner.contains_key(&node) && should_manage(view, node) {
        return attached(view, node);
    }
    if !attached(view, node) {
        return false;
    }
    if crate::systems::layout::anonymous_tables::moved(view, state, node) {
        return true;
    }
    let read = std::iter::once(node).chain(view.element_children(node));
    let discovery = discovery_for(view, state, read);
    let plan = partition_block_container(view, node, &discovery);
    let split_matches = match (&plan, state.inline_layout.splits.get(&node)) {
        (Some(plan), Some(current)) => plan.slots == current.slots && plan.run_children == current.run_children,
        (None, None) => true,
        _ => false,
    };
    let should_have_context = plan.is_some() || establishes_inline_context(view, node, &discovery);
    should_have_context != state.inline_layout.contexts.contains_key(&node) || !split_matches
}

fn attached(view: UITreeView<'_, '_>, mut node: Entity) -> bool {
    while let Some(parent) = view.parent(node) {
        node = parent;
    }
    node == view.root()
}

fn discover_subtree(view: UITreeView<'_, '_>, node: Entity, discovery: &mut Discovery) {
    if view.is_text(node) {
        return;
    }
    if let Some(plan) = partition_block_container(view, node, discovery) {
        discovery.roots.insert(node);
        let run_children = plan.run_children.clone();
        let slot_children: Vec<Entity> = plan
            .slots
            .iter()
            .filter_map(|slot| match *slot {
                BlockChildSlot::Node(child) => Some(child),
                BlockChildSlot::InlineRun(_) => None,
            })
            .collect();
        discovery.splits.insert(node, plan);
        for (run_idx, children) in run_children.into_iter().enumerate() {
            for child in children {
                collect_context_child(view, child, node, Some(run_idx), discovery);
            }
        }
        for child in slot_children {
            discover_subtree(view, child, discovery);
        }
        return;
    }
    if establishes_inline_context(view, node, discovery) {
        discovery.roots.insert(node);
        collect_context_content(view, node, node, discovery);
        return;
    }
    for child in view.element_children(node) {
        discover_subtree(view, child, discovery);
    }
}

fn collect_context_content(view: UITreeView<'_, '_>, element: Entity, root: Entity, discovery: &mut Discovery) {
    for &child in view.children(element) {
        collect_context_child(view, child, root, None, discovery);
    }
}

fn is_replaced_or_control(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    matches!(
        view.tag(idx),
        "img" | "video" | "svg" | "canvas" | "button" | "input" | "select" | "textarea" | "progress" | "meter"
    )
}

fn should_manage(view: UITreeView<'_, '_>, child: Entity) -> bool {
    if view.is_text(child) {
        return true;
    }
    let style = view.style(child);
    if matches!(style.position, Position::Absolute | Position::Fixed) || style.float != Float::None {
        return false;
    }
    style.display == Display::Contents || (style.display == Display::Inline && !is_replaced_or_control(view, child))
}

fn collect_context_child(
    view: UITreeView<'_, '_>,
    child: Entity,
    root: Entity,
    run_idx: Option<usize>,
    discovery: &mut Discovery,
) {
    if should_manage(view, child) {
        discovery.managed_by.insert(child, root);
        if !view.is_text(child) {
            for &grand in view.children(child) {
                collect_context_child(view, grand, root, run_idx, discovery);
            }
        }
    } else {
        discovery.box_owner.insert(child, root);
        if let (Some(run_idx), Some(plan)) = (run_idx, discovery.splits.get_mut(&root)) {
            plan.box_runs.insert(child, run_idx);
        }
        discover_subtree(view, child, discovery);
    }
}

fn is_block_container_for_split(display: Display) -> bool {
    matches!(
        display,
        Display::Block
            | Display::FlowRoot
            | Display::InlineBlock
            | Display::ListItem
            | Display::Table
            | Display::TableCell
            | Display::TableCaption
            | Display::TableHeaderGroup
            | Display::TableRowGroup
            | Display::TableFooterGroup
    )
}

fn child_is_block_or_float(view: UITreeView<'_, '_>, child: Entity) -> bool {
    if view.is_text(child) {
        return false;
    }
    let style = view.style(child);
    if matches!(style.position, Position::Absolute | Position::Fixed) || style.display == Display::None {
        return false;
    }
    if style.float != Float::None {
        return true;
    }
    match style.display {
        Display::Block
        | Display::Flex
        | Display::Grid
        | Display::FlowRoot
        | Display::ListItem
        | Display::Table
        | Display::TableHeaderGroup
        | Display::TableRowGroup
        | Display::TableFooterGroup
        | Display::TableRow
        | Display::TableCell
        | Display::TableCaption => true,
        Display::Contents => view
            .children(child)
            .iter()
            .any(|&grand| child_is_block_or_float(view, grand)),
        Display::Inline
        | Display::InlineBlock
        | Display::InlineFlex
        | Display::InlineGrid
        | Display::InlineTable
        | Display::TableColumn
        | Display::TableColumnGroup
        | Display::None => false,
    }
}

fn child_has_significant_inline(view: UITreeView<'_, '_>, child: Entity) -> bool {
    if view.is_text(child) {
        return whitespace::text_contributes(view, child);
    }
    let style = view.style(child);
    if style.display == Display::None || matches!(style.position, Position::Absolute | Position::Fixed) {
        return false;
    }
    if style.display == Display::Contents {
        return view
            .children(child)
            .iter()
            .any(|&grand| child_has_significant_inline(view, grand));
    }
    true
}

fn is_virtual_collection_container(view: UITreeView<'_, '_>, node: Entity) -> bool {
    matches!(view.tag(node), "acacia-list-view" | "acacia-tree-view")
        || (view.tag(node) == "table" && view.value(node, "acacia-items").is_some())
}

fn partition_block_container(view: UITreeView<'_, '_>, node: Entity, discovery: &Discovery) -> Option<SplitPlan> {
    if discovery.unresolved.contains(&node)
        || is_virtual_collection_container(view, node)
        || !is_block_container_for_split(view.style(node).display)
    {
        return None;
    }
    let children = view.children(node);
    if !children.iter().any(|&child| child_is_block_or_float(view, child)) {
        return None;
    }
    let mut plan = SplitPlan::default();
    let mut pending_inline: Vec<Entity> = Vec::new();
    let mut pending_oof: Vec<Entity> = Vec::new();
    let flush_inline = |plan: &mut SplitPlan, inline: &mut Vec<Entity>, oof: &mut Vec<Entity>| {
        let is_ws = |&c: &Entity| view.is_text(c) && !whitespace::text_contributes(view, c);
        let start = inline.iter().position(|c| !is_ws(c));
        let end = inline.iter().rposition(|c| !is_ws(c));
        if let (Some(s), Some(e)) = (start, end) {
            let trimmed: Vec<Entity> = inline[s..=e].to_vec();
            if trimmed.iter().any(|&c| child_has_significant_inline(view, c)) {
                let run_idx = plan.run_children.len();
                plan.slots.push(BlockChildSlot::InlineRun(run_idx));
                plan.run_children.push(trimmed);
            }
        }
        inline.clear();
        for c in oof.drain(..) {
            plan.slots.push(BlockChildSlot::Node(c));
        }
    };
    for &child in children {
        if view.is_text(child) {
            pending_inline.push(child);
        } else if matches!(view.style(child).position, Position::Absolute | Position::Fixed) {
            if pending_inline.is_empty() {
                plan.slots.push(BlockChildSlot::Node(child));
            } else {
                pending_oof.push(child);
            }
        } else if child_is_block_or_float(view, child) {
            flush_inline(&mut plan, &mut pending_inline, &mut pending_oof);
            plan.slots.push(BlockChildSlot::Node(child));
        } else {
            pending_inline.push(child);
        }
    }
    flush_inline(&mut plan, &mut pending_inline, &mut pending_oof);
    if plan.run_children.is_empty() {
        return None;
    }
    Some(plan)
}

fn establishes_inline_context(view: UITreeView<'_, '_>, node: Entity, discovery: &Discovery) -> bool {
    if crate::systems::controls::is_text_input(view, node) {
        return false;
    }
    if view.text(node).is_some() && !crate::systems::controls::select::is_select(view, node) {
        return true;
    }
    if matches!(
        view.style(node).display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    ) {
        return false;
    }
    if view
        .direct_text_nodes(node)
        .any(|text| whitespace::text_contributes(view, text))
    {
        return true;
    }

    let has_inline_content = span_paragraph_candidate(view, node)
        || (discovery.inline_atomic_generated.contains(&node)
            && !is_virtual_collection_container(view, node)
            && is_block_container_for_split(view.style(node).display)
            && view
                .element_children(node)
                .filter(|&child| in_flow_element(view, child))
                .all(|child| child_fits_inline_context(view, child)));
    has_inline_content
        && !discovery.unresolved.contains(&node)
        && !discovery.boxed_generated.contains(&node)
        && view
            .element_children(node)
            .all(|child| !discovery.boxed_generated.contains(&child))
}

pub(super) fn span_paragraph_candidate(view: UITreeView<'_, '_>, node: Entity) -> bool {
    if is_virtual_collection_container(view, node)
        || !is_block_container_for_split(view.style(node).display)
        || view.text(node).is_some()
    {
        return false;
    }
    if view
        .direct_text_nodes(node)
        .any(|text| whitespace::text_contributes(view, text))
    {
        return false;
    }
    let mut any_in_flow = false;
    let all_inline = view
        .element_children(node)
        .filter(|&child| in_flow_element(view, child))
        .all(|child| {
            any_in_flow = true;
            child_fits_inline_context(view, child)
        });
    any_in_flow && all_inline
}

fn in_flow_element(view: UITreeView<'_, '_>, node: Entity) -> bool {
    let style = view.style(node);
    style.display != Display::None && !matches!(style.position, Position::Absolute | Position::Fixed)
}

fn child_fits_inline_context(view: UITreeView<'_, '_>, child: Entity) -> bool {
    let style = view.style(child);
    if style.float != Float::None {
        return false;
    }
    if is_replaced_or_control(view, child) {
        return !matches!(
            style.display,
            Display::Block | Display::Flex | Display::Grid | Display::FlowRoot | Display::ListItem | Display::Table
        );
    }
    match style.display {
        Display::Contents => view
            .children(child)
            .iter()
            .filter(|&&grand| {
                if view.is_text(grand) {
                    return whitespace::text_contributes(view, grand);
                }
                in_flow_element(view, grand)
            })
            .all(|&grand| view.is_text(grand) || child_fits_inline_context(view, grand)),
        Display::Inline => true,
        Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable => true,
        _ => false,
    }
}

pub(super) fn pseudo_is_inline_atomic(style: &acacia_ui_style::ComputedStyle, in_flex_or_grid: bool) -> bool {
    !in_flex_or_grid
        && matches!(
            style.display,
            Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
        )
        && !matches!(style.position, Position::Absolute | Position::Fixed)
        && style.float == Float::None
}

fn node_depth(view: UITreeView<'_, '_>, mut node: Entity) -> usize {
    let mut depth = 0;
    while let Some(parent) = view.parent(node) {
        depth += 1;
        node = parent;
    }
    depth
}
