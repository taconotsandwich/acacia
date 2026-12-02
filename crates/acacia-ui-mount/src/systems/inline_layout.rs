use acacia_ui_core::dom::is_inline_text_element;
use acacia_ui_layout::LayoutTree;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::canvas_state::{InlineContextState, InlineLayoutState};
use crate::mounted::{MountedDom, MountedUiInstance};

pub(crate) mod cache;
mod collect;
mod format;
mod geometry;
mod inputs;
mod install;
pub(crate) mod structure;

pub(crate) use cache::FormatCache;
pub(crate) use inputs::style_changed;
pub(crate) use install::InstalledContext;

pub(crate) fn build_inline_layout_state(view: MountedDom<'_>, layout_tree: &mut LayoutTree) -> InlineLayoutState {
    let mut discovery = Discovery::default();
    discover_subtree(view, view.root(), &mut discovery);

    let mut roots: Vec<u32> = discovery.roots.iter().copied().collect();
    roots.sort_unstable();
    let mut contexts = HashMap::with_capacity(roots.len());
    for root in roots {
        let context = context_box(layout_tree, root);
        if let Some(parent) = view.nodes[root as usize].taffy_node {
            layout_tree.add_child(parent, context.taffy_node);
        }
        contexts.insert(root, context);
    }

    let mut boxes: Vec<(u32, u32)> = discovery.box_owner.iter().map(|(node, root)| (*node, *root)).collect();
    boxes.sort_unstable();
    for (node, root) in boxes {
        if let (Some(context), Some(child)) = (
            contexts.get(&root).map(|state| state.taffy_node),
            view.nodes[node as usize].taffy_node,
        ) {
            layout_tree.add_child(context, child);
        }
    }

    for parent_index in 0..view.len() {
        let parent = parent_index as u32;
        for &child in view.children(parent) {
            if discovery.managed_by.contains_key(&child)
                || discovery.box_owner.contains_key(&child)
                || discovery.roots.contains(&parent)
            {
                continue;
            }
            if let (Some(parent), Some(child)) = (
                view.nodes[parent as usize].taffy_node,
                view.nodes[child as usize].taffy_node,
            ) {
                layout_tree.add_child(parent, child);
            }
        }
    }

    InlineLayoutState {
        contexts,
        retired_contexts: HashMap::new(),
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
    if state.nodes[element as usize].taffy_node.is_some() && state.view().children(element).is_empty() {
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
        taffy_node: layout_tree.add_node(inline_context_style(0.0, 0.0, false), root),
        height: 0.0,
        max_content_size: [0.0, 0.0],
        intrinsic_size: [0.0, 0.0],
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
            // The anonymous box must contribute text width before its flex/grid
            // owner is measured. Measuring only after layout leaves an auto-sized
            // title at zero width and puts all its glyphs after the center point.
            let entry = cache::formatted(state, root, f32::INFINITY, font_system);
            let (measured, revision) = (entry.formatted.intrinsic_size, entry.revision);
            let context = state.inline_layout.contexts.get_mut(&root).unwrap();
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
        state.inline_layout.order = roots;
    }
    for (&root, context) in &state.inline_layout.contexts {
        let fill = inline_context_fills_width(state.style(root));
        state.layout_tree.set_style(
            context.taffy_node,
            inline_context_style(context.height, context.max_content_size[0], fill),
        );
    }

    for index in 0..state.node_count() {
        let index = index as u32;
        let hidden = state.inline_layout.manages(index)
            || (state.dom().node(index).is_text() && state.text_at(index).is_some_and(|text| text.trim().is_empty()));
        if hidden && let Some(taffy_node) = state.nodes[index as usize].taffy_node {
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

    let mut height_changed = false;
    for &root in &roots {
        let context_node = state.inline_layout.contexts[&root].taffy_node;
        let context_layout = state.layout_tree.layout(context_node);
        let width = if context_layout.width > 0.0 {
            context_layout.width
        } else {
            fallback_width
        };
        let entry = cache::formatted(state, root, width.max(0.0), font_system);
        let revision = entry.revision;
        if !install::is_current(state, root, revision, context_layout) {
            let formatted = state.inline_layout.formatted.laid_out(root).clone();
            install::install_context(state, root, revision, context_layout, formatted);
        }
        let fill = inline_context_fills_width(state.style(root));
        let context = state
            .inline_layout
            .contexts
            .get_mut(&root)
            .expect("inline context must remain installed");
        if (context.height - context.intrinsic_size[1]).abs() > f32::EPSILON {
            context.height = context.intrinsic_size[1];
            height_changed = true;
        }
        state.layout_tree.set_style(
            context.taffy_node,
            inline_context_style(context.height, context.max_content_size[0], fill),
        );
    }
    state.inline_layout.order = roots;
    height_changed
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
        | Display::TableCell => true,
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
        | Display::None => false,
    }
}

fn inline_context_style(height: f32, width: f32, fill: bool) -> taffy::Style {
    taffy::Style {
        display: taffy::Display::Flex,
        flex_direction: taffy::FlexDirection::Row,
        flex_wrap: taffy::FlexWrap::Wrap,
        align_items: taffy::AlignItems::FLEX_START,
        size: taffy::Size {
            width: taffy::Dimension::length(width.max(0.0)),
            height: taffy::Dimension::length(height.max(0.0)),
        },
        min_size: taffy::Size {
            width: if fill {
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

#[derive(Default)]
struct Discovery {
    roots: HashSet<u32>,
    managed_by: HashMap<u32, u32>,
    box_owner: HashMap<u32, u32>,
    boxed_generated: HashSet<u32>,
    /// Elements holding no paragraph with a restyle still ahead of them.
    unresolved: HashSet<u32>,
}

fn discovery_for(state: &MountedUiInstance, nodes: impl IntoIterator<Item = u32>) -> Discovery {
    let mut discovery = Discovery::default();
    for node in nodes {
        if acacia_ui_style::PseudoElement::BOXES.into_iter().any(|slot| {
            state
                .generated
                .get(node, slot)
                .is_some_and(|generated| !text_sized(&generated.computed_style))
        }) {
            discovery.boxed_generated.insert(node);
        }
        if state.nodes[node as usize]
            .dirty
            .contains(acacia_ui_layout::DirtyFlags::STYLE_DIRTY)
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
        .flat_map(|&node| [Some(node), view.parent(node)])
        .flatten()
        .collect();
    let moved: Vec<_> = candidates
        .into_iter()
        .filter(|&node| ownership_moved(state, node))
        .collect();
    state.pending_layout_structure.extend(&moved);
    !moved.is_empty() || !state.pending_layout_structure.is_empty()
}

fn ownership_moved(state: &MountedUiInstance, node: u32) -> bool {
    let view = state.view();
    if view.node(node).is_text() || state.inline_layout.manages(node) {
        return false;
    }
    let read = std::iter::once(node).chain(view.dom.element_children(node));
    establishes_inline_context(view, node, &discovery_for(state, read))
        != state.inline_layout.contexts.contains_key(&node)
        && attached(view, node)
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
    if establishes_inline_context(view, node, discovery) {
        discovery.roots.insert(node);
        collect_context_content(view, node, node, discovery);
        return;
    }
    for child in view.dom.element_children(node) {
        discover_subtree(view, child, discovery);
    }
}

fn collect_context_content(view: MountedDom<'_>, element: u32, root: u32, discovery: &mut Discovery) {
    for &child in view.children(element) {
        if view.node(child).is_text() {
            discovery.managed_by.insert(child, root);
        } else if view.style(child).display == acacia_ui_style::Display::Contents
            || is_inline_text_element(&view.node(child).tag)
        {
            discovery.managed_by.insert(child, root);
            collect_context_content(view, child, root, discovery);
        } else {
            discovery.box_owner.insert(child, root);
            discover_subtree(view, child, discovery);
        }
    }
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
    if view
        .dom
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
            .dom
            .element_children(node)
            .all(|child| !discovery.boxed_generated.contains(&child))
}

pub(super) fn span_paragraph_candidate(view: MountedDom<'_>, node: u32) -> bool {
    view.text(node).is_none()
        && !view
            .dom
            .direct_text_nodes(node)
            .any(|text| view.text(text).is_some_and(|text| !text.trim().is_empty()))
        && view.style(node).display == acacia_ui_style::Display::Block
        && view.dom.element_children(node).next().is_some()
        && view
            .dom
            .element_children(node)
            .all(|child| is_inline_text_element(&view.node(child).tag) && text_sized(view.style(child)))
}

fn text_sized(style: &acacia_ui_style::ComputedStyle) -> bool {
    use acacia_ui_style::LengthPercentageAuto::{Auto, None};
    [
        style.width,
        style.height,
        style.min_width,
        style.min_height,
        style.max_width,
        style.max_height,
    ]
    .into_iter()
    .all(|size| matches!(size, Auto | None))
}

fn node_depth(view: MountedDom<'_>, mut node: u32) -> usize {
    let mut depth = 0;
    while let Some(parent) = view.parent(node) {
        depth += 1;
        node = parent;
    }
    depth
}
