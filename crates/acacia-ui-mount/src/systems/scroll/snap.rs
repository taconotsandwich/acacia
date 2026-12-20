use std::collections::HashSet;

use acacia_ui_style::{
    ComputedStyle, Display, LengthPercentageAuto, ScrollSnapAlignValue, ScrollSnapAxis, ScrollSnapStop,
    ScrollSnapStrictness, ScrollSnapType,
};

use super::{AXES, ScrollArea, ScrollView, rect_within};

/// How far apart two offsets must be, in pixels, to count as different
/// positions when deciding which way a scroll travels.
const SNAP_EPSILON: f32 = 0.01;

/// Why a scroll offset is being snapped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SnapIntent {
    /// A scroll to a position: a re-snap after layout, a release with no
    /// velocity, a programmatic offset, a scroll into view, home or end.
    ReSnap,
    /// An intended-direction scroll from `origin`: a wheel, a fling, a page
    /// key, a scrollbar page or step.
    Directional { origin: [f32; 2] },
}

/// One snap position along an axis and whether a directional scroll may
/// pass over it.
#[derive(Clone, Copy, Debug)]
struct SnapCandidate {
    pos: f32,
    stop: ScrollSnapStop,
}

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

fn resolve_scroll_padding_edge(value: LengthPercentageAuto, basis: f32) -> f32 {
    match value {
        LengthPercentageAuto::Px(px) => px.max(0.0),
        LengthPercentageAuto::Percent(pct) => (basis * pct / 100.0).max(0.0),
        LengthPercentageAuto::Calc(id) => id.evaluate(basis).max(0.0),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content
        | LengthPercentageAuto::Stretch => 0.0,
    }
}

/// Resolve a scroll container's `scroll-padding` against its scrollport size
/// (`[width, height]`) into the snapport `[x, y, width, height]` (CSS Scroll Snap 1 §2.2).
pub(crate) fn resolved_snapport(style: &ComputedStyle, viewport: [f32; 2]) -> [f32; 4] {
    let mut left = resolve_scroll_padding_edge(style.scroll_padding.left, viewport[0]);
    let mut right = resolve_scroll_padding_edge(style.scroll_padding.right, viewport[0]);
    let mut top = resolve_scroll_padding_edge(style.scroll_padding.top, viewport[1]);
    let mut bottom = resolve_scroll_padding_edge(style.scroll_padding.bottom, viewport[1]);

    if left + right > viewport[0] && left + right > 0.0 {
        let scale = viewport[0].max(0.0) / (left + right);
        left *= scale;
        right *= scale;
    }
    if top + bottom > viewport[1] && top + bottom > 0.0 {
        let scale = viewport[1].max(0.0) / (top + bottom);
        top *= scale;
        bottom *= scale;
    }

    [
        left,
        top,
        (viewport[0] - left - right).max(0.0),
        (viewport[1] - top - bottom).max(0.0),
    ]
}

/// Outset a target's border box `[x, y, width, height]` by its `scroll-margin`
/// to form its scroll snap area (CSS Scroll Snap 1 §3.2).
pub(crate) fn snap_area_rect(rect: [f32; 4], style: &ComputedStyle) -> [f32; 4] {
    let sm = &style.scroll_margin;
    [
        rect[0] - sm.left,
        rect[1] - sm.top,
        (rect[2] + sm.left + sm.right).max(0.0),
        (rect[3] + sm.top + sm.bottom).max(0.0),
    ]
}

/// Snap `wanted` (clamped to `area`'s scrollable room) to the nearest qualifying
/// descendant snap position of `container` along the axes `scroll-snap-type`
/// captures. Positions align each target's `scroll-margin` snap area with the
/// container's `scroll-padding` snapport, and a directional scroll stops at the
/// first `scroll-snap-stop: always` position it would pass (CSS Scroll Snap 1
/// §6.2).
pub(crate) fn snap_offset(
    view: ScrollView<'_>,
    container: u32,
    area: &ScrollArea,
    wanted: [f32; 2],
    intent: SnapIntent,
) -> [f32; 2] {
    let clamped = area.clamped(wanted);
    let container_style = view.dom.style(container);
    let Some((active, strictness)) = snap_axes(container_style) else {
        return clamped;
    };
    let snapport = resolved_snapport(container_style, area.viewport);
    let candidates = collect_candidates(view, container, area, snapport, active);
    let mut out = clamped;
    for axis in AXES {
        if !active[axis] {
            continue;
        }
        if let SnapIntent::Directional { origin } = intent
            && let Some(stop) = first_stop_passed(&candidates[axis], origin[axis], clamped[axis])
        {
            out[axis] = stop;
            continue;
        }
        let Some(best) = candidates[axis]
            .iter()
            .map(|candidate| candidate.pos)
            .min_by(|a, b| (a - clamped[axis]).abs().total_cmp(&(b - clamped[axis]).abs()))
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

/// The `scroll-snap-stop: always` position nearest `origin` that a scroll from
/// `origin` to `wanted` would pass over or land on, if any.
fn first_stop_passed(candidates: &[SnapCandidate], origin: f32, wanted: f32) -> Option<f32> {
    let always = candidates
        .iter()
        .filter(|candidate| candidate.stop == ScrollSnapStop::Always)
        .map(|candidate| candidate.pos);
    if wanted > origin + SNAP_EPSILON {
        always
            .filter(|&pos| pos > origin + SNAP_EPSILON && pos <= wanted + SNAP_EPSILON)
            .min_by(f32::total_cmp)
    } else if wanted < origin - SNAP_EPSILON {
        always
            .filter(|&pos| pos < origin - SNAP_EPSILON && pos >= wanted - SNAP_EPSILON)
            .max_by(f32::total_cmp)
    } else {
        None
    }
}

fn collect_candidates(
    view: ScrollView<'_>,
    container: u32,
    area: &ScrollArea,
    snapport: [f32; 4],
    active: [bool; 2],
) -> [Vec<SnapCandidate>; 2] {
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
            let snap_area = snap_area_rect(rect, style);
            for axis in AXES {
                if !active[axis] {
                    continue;
                }
                let port_start = snapport[axis];
                let port_len = snapport[2 + axis];
                let raw = match align[axis] {
                    ScrollSnapAlignValue::None => continue,
                    ScrollSnapAlignValue::Start => snap_area[axis] - port_start,
                    ScrollSnapAlignValue::Center => {
                        snap_area[axis] - port_start + (snap_area[2 + axis] - port_len) * 0.5
                    }
                    ScrollSnapAlignValue::End => snap_area[axis] + snap_area[2 + axis] - (port_start + port_len),
                };
                candidates[axis].push(SnapCandidate {
                    pos: raw.clamp(0.0, limit[axis]),
                    stop: style.scroll_snap_stop,
                });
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
