use std::collections::HashSet;

use acacia_ui_style::{
    ComputedStyle, Display, ScrollSnapAlignValue, ScrollSnapAxis, ScrollSnapStrictness, ScrollSnapType,
};

use super::{AXES, ScrollArea, ScrollView, rect_within};

/// Which axes `style`'s `scroll-snap-type` captures, alongside its strictness.
pub(crate) fn snap_axes(style: &ComputedStyle) -> Option<([bool; 2], ScrollSnapStrictness)> {
    match style.scroll_snap_type {
        ScrollSnapType::None => None,
        ScrollSnapType::Typed { axis, strictness } => {
            let active = match axis {
                ScrollSnapAxis::X | ScrollSnapAxis::Inline => [true, false],
                ScrollSnapAxis::Y | ScrollSnapAxis::Block => [false, true],
                ScrollSnapAxis::Both => [true, true],
            };
            Some((active, strictness))
        }
    }
}

/// Snap `wanted` (clamped to `area`'s scrollable room) to the nearest qualifying
/// descendant snap position of `container` along the axes `scroll-snap-type` captures.
pub(crate) fn snap_offset(view: ScrollView<'_>, container: u32, area: &ScrollArea, wanted: [f32; 2]) -> [f32; 2] {
    let clamped = area.clamped(wanted);
    let Some((active, strictness)) = snap_axes(view.dom.style(container)) else {
        return clamped;
    };
    let candidates = collect_candidates(view, container, area, active);
    let mut out = clamped;
    for axis in AXES {
        if !active[axis] {
            continue;
        }
        let Some(&best) = candidates[axis]
            .iter()
            .min_by(|&&a, &&b| (a - clamped[axis]).abs().total_cmp(&(b - clamped[axis]).abs()))
        else {
            continue;
        };
        let threshold = match strictness {
            ScrollSnapStrictness::Mandatory => f32::INFINITY,
            ScrollSnapStrictness::Proximity => (area.viewport[axis] * 0.25).clamp(24.0, 96.0),
        };
        if (best - clamped[axis]).abs() <= threshold {
            out[axis] = best;
        }
    }
    out
}

fn collect_candidates(view: ScrollView<'_>, container: u32, area: &ScrollArea, active: [bool; 2]) -> [Vec<f32>; 2] {
    let mut candidates = [Vec::new(), Vec::new()];
    let limit = area.limit();
    let mut visited = HashSet::new();
    let mut stack = Vec::new();
    push_children(view, container, &mut visited, &mut stack);

    while let Some(desc) = stack.pop() {
        let style = view.dom.style(desc);
        if style.display == Display::None {
            continue;
        }
        let align = [style.scroll_snap_align.inline, style.scroll_snap_align.block];
        if ((active[0] && align[0] != ScrollSnapAlignValue::None)
            || (active[1] && align[1] != ScrollSnapAlignValue::None))
            && let Some(rect) = rect_within(view, container, desc)
        {
            for axis in AXES {
                if !active[axis] {
                    continue;
                }
                let raw = match align[axis] {
                    ScrollSnapAlignValue::None => continue,
                    ScrollSnapAlignValue::Start => rect[axis],
                    ScrollSnapAlignValue::Center => rect[axis] + (rect[2 + axis] - area.viewport[axis]) * 0.5,
                    ScrollSnapAlignValue::End => rect[axis] + rect[2 + axis] - area.viewport[axis],
                };
                candidates[axis].push(raw.clamp(0.0, limit[axis]));
            }
        }
        let cuts = style.overflow();
        if !cuts.x.clips() && !cuts.y.clips() {
            push_children(view, desc, &mut visited, &mut stack);
        }
    }

    candidates
}

fn push_children(view: ScrollView<'_>, parent: u32, visited: &mut HashSet<u32>, stack: &mut Vec<u32>) {
    for &child in view.dom.children(parent) {
        if let Some(taffy_id) = view.dom.live_node(child).and_then(|live| live.state().taffy_node)
            && view.layout_tree.is_out_of_flow(taffy_id)
        {
            continue;
        }
        if visited.insert(child) {
            stack.push(child);
        }
    }
    if let Some(parent_taffy) = view.dom.live_node(parent).and_then(|live| live.state().taffy_node) {
        for &hoisted in view.layout_tree.hoisted_children(parent_taffy) {
            let child = view.layout_tree.node_data(hoisted).dom_index;
            if child != parent && visited.insert(child) {
                stack.push(child);
            }
        }
    }
}
