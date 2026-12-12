use acacia_ui_layout::LayoutTree;
use acacia_ui_style::{Display, Float, Position};
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::canvas_state::{BlockChildSlot, InlineContextState, InlineLayoutState, SplitBlockRuns};
use crate::mounted::{MountedDom, MountedUiInstance};

pub(crate) mod cache;
mod collect;
mod edges;
mod format;
mod geometry;
mod inputs;
mod install;
mod lines;
pub(crate) mod structure;
mod wrapping;

pub(crate) use cache::FormatCache;
pub(crate) use inputs::style_changed;
pub(crate) use install::InstalledContext;

pub(crate) fn build_inline_layout_state(view: MountedDom<'_>, layout_tree: &mut LayoutTree) -> InlineLayoutState {
    let mut discovery = Discovery::default();
    discover_subtree(view, view.root(), &mut discovery);

    let mut roots: Vec<u32> = discovery.roots.iter().copied().collect();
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
            if let Some(parent) = view.live_node(root).and_then(|n| n.state().taffy_node) {
                for slot in &plan.slots {
                    match *slot {
                        BlockChildSlot::Node(child) => {
                            if let Some(taffy) = view.live_node(child).and_then(|n| n.state().taffy_node) {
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
        } else if let Some(parent) = view.live_node(root).and_then(|n| n.state().taffy_node) {
            layout_tree.add_child(parent, context.taffy_node);
        }
        contexts.insert(root, context);
    }

    let mut boxes: Vec<(u32, u32)> = discovery.box_owner.iter().map(|(node, root)| (*node, *root)).collect();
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
        if let (Some(context), Some(child)) = (target_taffy, view.live_node(node).and_then(|n| n.state().taffy_node)) {
            layout_tree.add_child(context, child);
        }
    }

    for live in view.live_nodes() {
        let parent = live.index();
        if discovery.splits.contains_key(&parent) {
            continue;
        }
        let Some(parent_taffy) = live.state().taffy_node else {
            continue;
        };
        for &child in view.children(parent) {
            if discovery.managed_by.contains_key(&child)
                || discovery.box_owner.contains_key(&child)
                || discovery.roots.contains(&parent)
            {
                continue;
            }
            if let Some(child_taffy) = view.live_node(child).and_then(|n| n.state().taffy_node) {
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
        formatted: FormatCache::default(),
        installed: HashMap::new(),
    }
}

/// Reserve first-write ownership immediately; its child list is attached with
/// the rest of the batch at the frame boundary.
pub(crate) fn stage_context(state: &mut MountedUiInstance, element: u32) {
    if state
        .view()
        .live_node(element)
        .is_some_and(|n| n.state().taffy_node.is_some())
        && state.view().children(element).is_empty()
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

/// A new anonymous context box for `root`, not yet sized to its text.
fn context_box(layout_tree: &mut LayoutTree, root: u32) -> InlineContextState {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::LayoutNode(root));
    InlineContextState {
        taffy_node: layout_tree.add_node(inline_context_style(0.0, 0.0, false, false), root),
        height: 0.0,
        max_content_size: [0.0, 0.0],
        intrinsic_size: [0.0, 0.0],
        first_baseline: None,
        last_baseline: None,
        input_revision: 0,
        intrinsic_revision: 0,
        natural_revision: 0,
        prepared_revision: 0,
        depth: 0,
    }
}

pub(super) fn prepare_inline_layout_styles(
    state: &mut MountedUiInstance,
    font_system: Option<&mut acacia_ui_text::FontSystem>,
    fallback_width: f32,
) {
    inputs::refresh_order(state);
    if let Some(font_system) = font_system {
        let roots = std::mem::take(&mut state.inline_layout.order);
        for &root in &roots {
            let run_count = state.inline_layout.run_count(root);
            for run_index in 0..run_count {
                // The anonymous box must contribute text width before its flex/grid
                // owner is measured. Measuring only after layout leaves an auto-sized
                // title at zero width and puts all its glyphs after the center point.
                let entry = cache::formatted(state, root, run_index, f32::INFINITY, font_system);
                let (measured, revision) = (entry.formatted.intrinsic_size, entry.revision);
                let context = state.inline_layout.context_at_mut(root, run_index);
                if context.prepared_revision == revision && measured[0].is_finite() {
                    continue;
                }
                context.prepared_revision = revision;
                let width = measured[0];
                let width = if width.is_finite() {
                    // Taffy rounds boxes to pixels; never round a measured line down
                    // far enough to wrap a word that fitted its intrinsic width.
                    width.ceil()
                } else {
                    fallback_width
                };
                if context.max_content_size != [width, measured[1]] {
                    context.max_content_size = [width, measured[1]];
                    context.natural_revision = context
                        .natural_revision
                        .checked_add(1)
                        .expect("inline natural revision exhausted");
                }
            }
        }
        state.inline_layout.order = roots;
    }
    for (&root, context) in &state.inline_layout.contexts {
        let fill = inline_context_fills_width(state.style(root));
        let float_aware = bfc_has_floats(state, root);
        state.layout_tree.set_style(
            context.taffy_node,
            inline_context_style(context.height, context.max_content_size[0], fill, float_aware),
        );
        if let Some(split) = state.inline_layout.splits.get(&root) {
            for extra in &split.extra_contexts {
                state.layout_tree.set_style(
                    extra.taffy_node,
                    inline_context_style(extra.height, extra.max_content_size[0], fill, float_aware),
                );
            }
        }
    }

    let mut cursor = 0u32;
    while let Some(index) = state.next_live_index(cursor) {
        cursor = index + 1;
        let taffy_node = {
            let view = state.view();
            let Some(live) = view.live_node(index) else {
                continue;
            };
            let hidden = state.inline_layout.manages(index)
                || (live.node().is_text() && view.text(index).is_some_and(|text| text.trim().is_empty()));
            hidden.then(|| live.state().taffy_node).flatten()
        };
        if let Some(taffy_node) = taffy_node {
            let style = taffy::Style {
                display: taffy::Display::None,
                ..taffy::Style::default()
            };
            state.layout_tree.set_style(taffy_node, style);
        }
    }
}

pub(super) fn format_inline_layout(
    state: &mut MountedUiInstance,
    font_system: &mut acacia_ui_text::FontSystem,
    fallback_width: f32,
) -> bool {
    let roots = std::mem::take(&mut state.inline_layout.order);

    let mut changed = false;
    for &root in &roots {
        let fill = inline_context_fills_width(state.style(root));
        let float_aware = bfc_has_floats(state, root);
        let run_count = state.inline_layout.run_count(root);
        for run_index in 0..run_count {
            let context_node = state.inline_layout.context_at(root, run_index).taffy_node;
            let context_layout = state.layout_tree.layout(context_node);
            let width = if context_layout.width > 0.0 {
                context_layout.width
            } else {
                fallback_width
            };
            let entry = cache::formatted(state, root, run_index, width.max(0.0), font_system);
            let revision = entry.revision;
            let first_baseline = entry.formatted.first_baseline;
            let last_baseline = entry.formatted.last_baseline;
            if !install::is_current(state, root, run_index, revision, context_layout) {
                let formatted = state.inline_layout.formatted.laid_out(root, run_index).clone();
                install::install_context(state, root, run_index, revision, context_layout, formatted);
            }
            let context = state.inline_layout.context_at_mut(root, run_index);
            inputs::set_baselines(context, first_baseline, last_baseline);
            if (context.height - context.intrinsic_size[1]).abs() > f32::EPSILON {
                context.height = context.intrinsic_size[1];
                changed = true;
            }
            let baseline = context.first_baseline;
            let taffy_node = context.taffy_node;
            state.layout_tree.set_style(
                taffy_node,
                inline_context_style(context.height, context.max_content_size[0], fill, float_aware),
            );
            if state.layout_tree.set_explicit_baseline(taffy_node, baseline) {
                changed = true;
            }
        }
    }
    state.inline_layout.order = roots;
    changed
}

fn inline_context_fills_width(style: &acacia_ui_style::ComputedStyle) -> bool {
    use acacia_ui_style::{AlignItems, Display, FlexDirection};

    // Intrinsic width sizes row flex items, while block/grid formatting and
    // stretched column items give their text the available content width.
    // Keep explicit column cross-axis alignment on the intrinsic text box.
    match style.display {
        Display::Block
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
        Display::Flex => {
            matches!(
                style.flex_direction,
                FlexDirection::Column | FlexDirection::ColumnReverse
            ) && style.align_items == AlignItems::Stretch
        }
        Display::Inline
        | Display::InlineBlock
        | Display::InlineFlex
        | Display::InlineGrid
        | Display::InlineTable
        | Display::Contents
        | Display::TableColumn
        | Display::TableColumnGroup
        | Display::None => false,
    }
}

fn inline_context_style(height: f32, width: f32, fill: bool, float_aware: bool) -> taffy::Style {
    taffy::Style {
        display: taffy::Display::Flex,
        flex_direction: taffy::FlexDirection::Row,
        flex_wrap: taffy::FlexWrap::Wrap,
        align_items: taffy::AlignItems::FLEX_START,
        size: taffy::Size {
            width: if float_aware {
                taffy::Dimension::auto()
            } else {
                taffy::Dimension::length(width.max(0.0))
            },
            height: taffy::Dimension::length(height.max(0.0)),
        },
        min_size: taffy::Size {
            width: if fill && !float_aware {
                taffy::LengthPercentageAuto::percent(1.0)
            } else {
                taffy::LengthPercentageAuto::length(0.0)
            },
            height: taffy::LengthPercentageAuto::auto(),
        },
        max_size: taffy::Size {
            width: taffy::LengthPercentageAuto::percent(1.0),
            height: taffy::LengthPercentageAuto::auto(),
        },
        ..taffy::Style::default()
    }
}

fn bfc_has_floats(state: &MountedUiInstance, node: u32) -> bool {
    let view = state.view();
    let mut curr = node;
    loop {
        if view.children(curr).iter().any(|&c| {
            !view.node(c).is_text() && view.style(c).display != Display::None && view.style(c).float != Float::None
        }) {
            return true;
        }
        let s = view.style(curr);
        let keeps_bfc = s.display == Display::Block
            && !matches!(s.position, Position::Absolute | Position::Fixed)
            && s.float == Float::None
            && s.overflow_x == acacia_ui_style::Overflow::Visible
            && s.overflow_y == acacia_ui_style::Overflow::Visible
            && s.align_content == acacia_ui_style::AlignContent::Normal;
        if !keeps_bfc {
            return false;
        }
        let Some(parent) = view.parent(curr) else {
            return false;
        };
        curr = parent;
    }
}

#[derive(Default)]
pub(super) struct SplitPlan {
    pub(super) slots: Vec<BlockChildSlot>,
    pub(super) run_children: Vec<Vec<u32>>,
    pub(super) box_runs: HashMap<u32, usize>,
}

#[derive(Default)]
struct Discovery {
    roots: HashSet<u32>,
    splits: HashMap<u32, SplitPlan>,
    managed_by: HashMap<u32, u32>,
    box_owner: HashMap<u32, u32>,
    boxed_generated: HashSet<u32>,
    /// Elements holding no paragraph with a restyle still ahead of them.
    unresolved: HashSet<u32>,
}

fn discovery_for(state: &MountedUiInstance, nodes: impl IntoIterator<Item = u32>) -> Discovery {
    let mut discovery = Discovery::default();
    for node in nodes {
        let owner_in_flex_grid =
            crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(state.view(), node);
        if acacia_ui_style::PseudoElement::BOXES.into_iter().any(|slot| {
            state.generated.get(node, slot).is_some_and(|generated| {
                !crate::systems::geometry::stacking::pseudo_fits_inline_text_only(
                    &generated.computed_style,
                    owner_in_flex_grid,
                )
            })
        }) {
            discovery.boxed_generated.insert(node);
        }
        if state
            .view()
            .live_node(node)
            .is_some_and(|live| live.state().dirty.contains(acacia_ui_layout::DirtyFlags::STYLE_DIRTY))
            && !state.inline_layout.contexts.contains_key(&node)
        {
            discovery.unresolved.insert(node);
        }
    }
    discovery
}

/// Queue what the styles of `resolved` moved in or out of owning a paragraph,
/// reporting whether anything moved.
///
/// Owning one reads the styles of an element and of its element children, so
/// only a resolved node and its parent can have moved.
pub(super) fn queue_moved_ownership(state: &mut MountedUiInstance, resolved: &[u32]) -> bool {
    let view = state.view();
    let candidates: BTreeSet<_> = resolved
        .iter()
        .flat_map(|&node| {
            [
                Some(node),
                view.parent(node),
                inputs::nearest_layout_ancestor(state, node),
                state.inline_layout.context_root(node),
            ]
        })
        .flatten()
        .collect();
    let moved: Vec<_> = candidates
        .into_iter()
        .filter(|&node| ownership_moved(state, node))
        .collect();
    state.pending_layout_structure.extend(&moved);
    let contents_moved = std::mem::take(&mut state.inline_layout.pending_contents_structure);
    !moved.is_empty() || contents_moved
}

fn ownership_moved(state: &MountedUiInstance, node: u32) -> bool {
    let view = state.view();
    if view.node(node).is_text() {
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
    let read = std::iter::once(node).chain(view.element_children(node));
    let discovery = discovery_for(state, read);
    let plan = partition_block_container(view, node, &discovery);
    let split_matches = match (&plan, state.inline_layout.splits.get(&node)) {
        (Some(plan), Some(current)) => plan.slots == current.slots && plan.run_children == current.run_children,
        (None, None) => true,
        _ => false,
    };
    let should_have_context = plan.is_some() || establishes_inline_context(view, node, &discovery);
    should_have_context != state.inline_layout.contexts.contains_key(&node) || !split_matches
}

/// A freed copy keeps its contexts for the record it is projected through next
/// and is reconciled when it is attached again.
fn attached(view: MountedDom<'_>, mut node: u32) -> bool {
    while let Some(parent) = view.parent(node) {
        node = parent;
    }
    node == view.root()
}

fn discover_subtree(view: MountedDom<'_>, node: u32, discovery: &mut Discovery) {
    if view.node(node).is_text() {
        return;
    }
    if let Some(plan) = partition_block_container(view, node, discovery) {
        discovery.roots.insert(node);
        let run_children = plan.run_children.clone();
        let slot_children: Vec<u32> = plan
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

fn collect_context_content(view: MountedDom<'_>, element: u32, root: u32, discovery: &mut Discovery) {
    for &child in view.children(element) {
        collect_context_child(view, child, root, None, discovery);
    }
}

fn is_replaced_or_control(view: MountedDom<'_>, idx: u32) -> bool {
    let tag = view.node(idx).tag.as_str();
    matches!(
        tag,
        "img" | "video" | "svg" | "canvas" | "button" | "input" | "select" | "textarea" | "progress"
    ) || (tag == "kbd" && view.value(idx, "acacia-input-action").is_some())
}

fn should_manage(view: MountedDom<'_>, child: u32) -> bool {
    if view.node(child).is_text() {
        return true;
    }
    let style = view.style(child);
    if matches!(style.position, Position::Absolute | Position::Fixed) || style.float != Float::None {
        return false;
    }
    style.display == Display::Contents || (style.display == Display::Inline && !is_replaced_or_control(view, child))
}

fn collect_context_child(
    view: MountedDom<'_>,
    child: u32,
    root: u32,
    run_idx: Option<usize>,
    discovery: &mut Discovery,
) {
    if should_manage(view, child) {
        discovery.managed_by.insert(child, root);
        if !view.node(child).is_text() {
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

fn child_is_block_or_float(view: MountedDom<'_>, child: u32) -> bool {
    if view.node(child).is_text() {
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

fn child_has_significant_inline(view: MountedDom<'_>, child: u32) -> bool {
    if view.node(child).is_text() {
        return view.text(child).is_some_and(|text| !text.trim().is_empty());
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

fn is_virtual_collection_container(view: MountedDom<'_>, node: u32) -> bool {
    matches!(view.node(node).tag.as_str(), "acacia-list-view" | "acacia-tree-view")
        || (view.node(node).tag == "table" && view.value(node, "acacia-items").is_some())
}

fn partition_block_container(view: MountedDom<'_>, node: u32, discovery: &Discovery) -> Option<SplitPlan> {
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
    let mut pending_inline: Vec<u32> = Vec::new();
    let mut pending_oof: Vec<u32> = Vec::new();
    let flush_inline = |plan: &mut SplitPlan, inline: &mut Vec<u32>, oof: &mut Vec<u32>| {
        let is_ws = |&c: &u32| view.node(c).is_text() && view.text(c).is_none_or(|t| t.trim().is_empty());
        let start = inline.iter().position(|c| !is_ws(c));
        let end = inline.iter().rposition(|c| !is_ws(c));
        if let (Some(s), Some(e)) = (start, end) {
            let trimmed: Vec<u32> = inline[s..=e].to_vec();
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
        if view.node(child).is_text() {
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

fn establishes_inline_context(view: MountedDom<'_>, node: u32, discovery: &Discovery) -> bool {
    // A run held on an initially empty element uses the same anonymous
    // formatting context as authored text children, without adding DOM nodes.
    if view.text(node).is_some()
        && !crate::systems::controls::is_text_input(view, node)
        && !crate::systems::controls::select::is_select(view, node)
    {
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
        .any(|text| view.text(text).is_some_and(|text| !text.trim().is_empty()))
    {
        return true;
    }

    // A block's paragraph may consist entirely of styled or bound spans sized
    // by their text. Explicitly sized elements remain boxes, as do flex/grid
    // items; moving their contents into a paragraph would discard those sizes.
    // Only a resolved style can say an element is a block, so one still waiting
    // for its restyle starts nothing yet.
    span_paragraph_candidate(view, node)
        && !discovery.unresolved.contains(&node)
        && !discovery.boxed_generated.contains(&node)
        && view
            .element_children(node)
            .all(|child| !discovery.boxed_generated.contains(&child))
}

pub(super) fn span_paragraph_candidate(view: MountedDom<'_>, node: u32) -> bool {
    if is_virtual_collection_container(view, node)
        || !is_block_container_for_split(view.style(node).display)
        || view.text(node).is_some()
    {
        return false;
    }
    if view
        .direct_text_nodes(node)
        .any(|text| view.text(text).is_some_and(|text| !text.trim().is_empty()))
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

fn in_flow_element(view: MountedDom<'_>, node: u32) -> bool {
    let style = view.style(node);
    style.display != Display::None && !matches!(style.position, Position::Absolute | Position::Fixed)
}

fn child_fits_inline_context(view: MountedDom<'_>, child: u32) -> bool {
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
                if view.node(grand).is_text() {
                    return view.text(grand).is_some_and(|text| !text.trim().is_empty());
                }
                in_flow_element(view, grand)
            })
            .all(|&grand| view.node(grand).is_text() || child_fits_inline_context(view, grand)),
        Display::Inline => true,
        Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable => true,
        _ => false,
    }
}

fn node_depth(view: MountedDom<'_>, mut node: u32) -> usize {
    let mut depth = 0;
    while let Some(parent) = view.parent(node) {
        depth += 1;
        node = parent;
    }
    depth
}
