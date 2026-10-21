use std::collections::{HashMap, HashSet};

use acacia_ui_layout::LayoutTree;

use crate::canvas_state::{InlineContextState, InlineLayoutState};
use crate::mounted::{MountedDom, MountedUiInstance};

mod cache;
mod format;
mod geometry;
mod install;
mod structure;

pub(crate) use cache::FormatCache;

pub(crate) fn build_inline_layout_state(
    view: MountedDom<'_>,
    layout_tree: &mut LayoutTree,
) -> InlineLayoutState {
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

    let mut boxes: Vec<(u32, u32)> = discovery
        .box_owner
        .iter()
        .map(|(node, root)| (*node, *root))
        .collect();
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
        managed_by: discovery.managed_by,
        box_owner: discovery.box_owner,
        node_boxes: HashMap::new(),
        fragments: HashMap::new(),
        formatted: FormatCache::default(),
    }
}

/// Give `element` the anonymous formatting context for the text it now holds
/// on itself, as a scaffold build would: the context becomes the element's
/// layout child, between any derived boxes it has.
///
/// Returns `false` when that cannot be done in place, because the element has
/// document children the context would take over.
pub(crate) fn establish_context(state: &mut MountedUiInstance, element: u32) -> bool {
    if !state.view().children(element).is_empty() {
        return false;
    }
    // A node with no layout node is a copy a projection has just made. The
    // scaffold build that gives it one finds this context from its text.
    let Some(parent) = state.nodes[element as usize].taffy_node else {
        return true;
    };
    let context = context_box(&mut state.layout_tree, element);
    let mut children = vec![context.taffy_node];
    state.generated.bracket(element, &mut children);
    state.layout_tree.set_children(parent, &children);
    state.inline_layout.contexts.insert(element, context);
    true
}

/// A new anonymous context box for `root`, not yet sized to its text.
fn context_box(layout_tree: &mut LayoutTree, root: u32) -> InlineContextState {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::LayoutNode(root));
    InlineContextState {
        taffy_node: layout_tree.add_node(inline_context_style(0.0, 0.0, false), root),
        height: 0.0,
        max_content_width: 0.0,
        intrinsic_size: [0.0, 0.0],
    }
}

pub(super) fn prepare_inline_layout_styles(
    state: &mut MountedUiInstance,
    font_system: Option<&mut acacia_ui_text::FontSystem>,
    fallback_width: f32,
) {
    if let Some(font_system) = font_system {
        let mut roots: Vec<u32> = state.inline_layout.contexts.keys().copied().collect();
        roots.sort_by_key(|root| std::cmp::Reverse(node_depth(state.view(), *root)));
        for root in roots {
            // The anonymous box must contribute text width before its flex/grid
            // owner is measured. Measuring only after layout leaves an auto-sized
            // title at zero width and puts all its glyphs after the center point.
            let measured = cache::formatted(state, root, f32::INFINITY, font_system).intrinsic_size;
            let context = state.inline_layout.contexts.get_mut(&root).unwrap();
            let width = measured[0];
            context.max_content_width = if width.is_finite() {
                // Taffy rounds boxes to pixels; never round a measured line down
                // far enough to wrap a word that fitted its intrinsic width.
                width.ceil()
            } else {
                fallback_width
            };
            context.intrinsic_size = [context.max_content_width, measured[1]];
        }
    }
    for (&root, context) in &state.inline_layout.contexts {
        let fill = inline_context_fills_width(state.style(root));
        state.layout_tree.set_style(
            context.taffy_node,
            inline_context_style(context.height, context.max_content_width, fill),
        );
    }

    for index in 0..state.node_count() {
        let index = index as u32;
        let hidden = state.inline_layout.manages(index)
            || (state.dom().node(index).is_text()
                && state
                    .text_at(index)
                    .is_some_and(|text| text.trim().is_empty()));
        if hidden {
            if let Some(taffy_node) = state.nodes[index as usize].taffy_node {
                let style = taffy::Style {
                    display: taffy::Display::None,
                    ..taffy::Style::default()
                };
                state.layout_tree.set_style(taffy_node, style);
            }
        }
    }
}

pub(super) fn format_inline_layout(
    state: &mut MountedUiInstance,
    font_system: &mut acacia_ui_text::FontSystem,
    fallback_width: f32,
) -> bool {
    state.inline_layout.node_boxes.clear();
    state.inline_layout.fragments.clear();

    let mut roots: Vec<u32> = state.inline_layout.contexts.keys().copied().collect();
    roots.sort_by_key(|root| std::cmp::Reverse(node_depth(state.view(), *root)));

    let mut height_changed = false;
    for root in roots {
        let context_node = state.inline_layout.contexts[&root].taffy_node;
        let context_layout = state.layout_tree.layout(context_node);
        let width = if context_layout.width > 0.0 {
            context_layout.width
        } else {
            fallback_width
        };
        let formatted = cache::formatted(state, root, width.max(0.0), font_system).clone();

        install::install_context(state, root, context_layout, formatted);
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
            inline_context_style(context.height, context.max_content_width, fill),
        );
    }
    height_changed
}

fn inline_context_fills_width(style: &acacia_ui_style::ComputedStyle) -> bool {
    use acacia_ui_style::{AlignItems, Display, FlexDirection};

    // Intrinsic width sizes row flex items, while block/grid formatting and
    // stretched column items give their text the available content width.
    // Keep explicit column cross-axis alignment on the intrinsic text box.
    match style.display {
        Display::Block | Display::Grid => true,
        Display::Flex => {
            matches!(
                style.flex_direction,
                FlexDirection::Column | FlexDirection::ColumnReverse
            ) && style.align_items == AlignItems::Stretch
        }
        Display::None => false,
    }
}

fn inline_context_style(height: f32, width: f32, fill: bool) -> taffy::Style {
    taffy::Style {
        display: taffy::Display::Flex,
        flex_direction: taffy::FlexDirection::Row,
        flex_wrap: taffy::FlexWrap::Wrap,
        align_items: Some(taffy::AlignItems::FLEX_START),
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
}

fn discover_subtree(view: MountedDom<'_>, node: u32, discovery: &mut Discovery) {
    if view.node(node).is_text() {
        return;
    }
    if establishes_inline_context(view, node) {
        discovery.roots.insert(node);
        collect_context_content(view, node, node, discovery);
        return;
    }
    for child in view.dom.element_children(node) {
        discover_subtree(view, child, discovery);
    }
}

fn collect_context_content(
    view: MountedDom<'_>,
    element: u32,
    root: u32,
    discovery: &mut Discovery,
) {
    for &child in view.children(element) {
        if view.node(child).is_text() {
            discovery.managed_by.insert(child, root);
        } else if is_inline_text_element(&view.node(child).tag) {
            discovery.managed_by.insert(child, root);
            collect_context_content(view, child, root, discovery);
        } else {
            discovery.box_owner.insert(child, root);
            discover_subtree(view, child, discovery);
        }
    }
}

fn establishes_inline_context(view: MountedDom<'_>, node: u32) -> bool {
    // A run held on an initially empty element uses the same anonymous
    // formatting context as authored text children, without adding DOM nodes.
    if view.text(node).is_some()
        && !crate::systems::controls::is_text_input(view, node)
        && !crate::systems::controls::select::is_select(view, node)
    {
        return true;
    }
    view.dom
        .direct_text_nodes(node)
        .any(|text| view.text(text).is_some_and(|text| !text.trim().is_empty()))
}

pub(super) fn is_inline_text_element(tag: &str) -> bool {
    matches!(
        tag,
        "span" | "label" | "b" | "strong" | "i" | "em" | "small" | "code" | "s" | "u"
    )
}

fn node_depth(view: MountedDom<'_>, mut node: u32) -> usize {
    let mut depth = 0;
    while let Some(parent) = view.parent(node) {
        depth += 1;
        node = parent;
    }
    depth
}
