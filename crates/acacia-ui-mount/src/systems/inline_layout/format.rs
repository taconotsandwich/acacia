use acacia_core::Rect;
use acacia_ui_style::{Direction, PseudoElement, TextAlign, TextOverflow, VerticalAlign};
use acacia_ui_text::{
    BreakPolicy, FontSystem, InlinePreparation, LineBreaks, LineOverflow, PreparedText, RichShapingOptions, RichSpan,
    ShapedLine, ShapedText, ShapingSpan, TextShaper, fitted_size,
};
use std::collections::{HashMap, HashSet};

use crate::mounted::MountedUiInstance;

use super::edges::{
    OwnerEdgeInsets, baseline_relative_top, chain_baseline_shift, effective_owners, font_box, item_style, owner_edges,
    parent_style,
};
use super::lines::{LineBox, LineResolver, PlacedBox, PlacedGlyph};
use super::wrapping::{
    can_wrap_between, find_glued_cluster_end, find_glued_tail_start, is_inline_word_separator, item_owners,
    item_wraps_internally, max_item_line_height, prepare_text_items, prepared_of, split_items_after_line,
    trim_leading_space, wrapped,
};
use crate::systems::layout::font_style;

#[derive(Clone, Default)]
pub struct FormattedContext {
    pub(super) intrinsic_size: [f32; 2],
    pub(super) first_baseline: Option<f32>,
    pub(super) last_baseline: Option<f32>,
    pub(super) node_boxes: HashMap<u32, Rect>,
    pub fragments: HashMap<u32, Vec<Rect>>,
    pub shapes: HashMap<u32, ShapedText>,
}

#[derive(Clone)]
pub(super) enum InlineItem {
    Text {
        node: u32,
        owners: Vec<u32>,
        pseudo: Option<PseudoElement>,
        text: PreparedText,
    },
    Break {
        node: u32,
        owners: Vec<u32>,
    },
    Wbr {
        node: u32,
        owners: Vec<u32>,
    },
    /// An atomic inline box, at the border box size its layout gave it
    /// for these lines, with the baseline that layout reported from its top.
    Box {
        node: u32,
        owners: Vec<u32>,
        size: [f32; 2],
        baseline: Option<f32>,
    },
}

impl InlineItem {
    pub(super) fn effective_owners(&self, state: &MountedUiInstance, root: u32) -> Vec<u32> {
        match self {
            Self::Text { node, owners, .. } | Self::Break { node, owners } | Self::Wbr { node, owners } => {
                effective_owners(state, root, *node, owners)
            }
            Self::Box { owners, .. } => effective_owners(state, root, root, owners),
        }
    }
}

struct LineEdgeSpan {
    start_idx: usize,
    end_idx: usize,
    is_first_line: bool,
    is_last_line: bool,
    mark_opening: bool,
}

pub(super) struct Formatter<'a> {
    pub(super) state: &'a MountedUiInstance,
    pub(super) root: u32,
    pub(super) width: f32,
    /// The definite height percentages on the lines resolve against, or
    /// infinite.
    pub(super) container_height: f32,
    pub(super) breaks: BreakPolicy,
    pub(super) default_line_height: f32,
    pub(super) scale: f32,
    pub(super) elide: bool,
    pub(super) lines: Vec<LineBox>,
    pub(super) glyphs: Vec<PlacedGlyph>,
    pub(super) boxes: Vec<PlacedBox>,
    pub(super) owner_spans: HashMap<u32, (usize, usize)>,
    pub(super) opened_owners: HashSet<u32>,
    pub(super) applied_edges: HashMap<(u32, usize), (f32, f32)>,
    pub(super) empty_fragments: Vec<(u32, usize, Rect)>,
    /// The floats the lines are shortened beside, until a line is below
    /// every one of them.
    floats: Option<FloatBands<'a>>,
    /// Where the current line is expected to start, from the heights of
    /// the lines before it.
    line_top: f32,
}

/// The stretch of a line at `y` that is `height` tall which no float
/// covers, as its start and width in the context's content box; `None`
/// once no float reaches that far down.
pub(super) type FloatBands<'f> = &'f dyn Fn(f32, f32) -> Option<[f32; 2]>;

/// Where a context's lines go: the width they are broken at, the definite
/// height percentages on them resolve against (infinite when there is
/// none), and the floats beside them.
#[derive(Clone, Copy)]
pub(super) struct LineSpace<'f> {
    pub(super) width: f32,
    pub(super) container_height: f32,
    pub(super) floats: Option<FloatBands<'f>>,
}

pub(super) fn format_context(
    state: &MountedUiInstance,
    root: u32,
    space: LineSpace<'_>,
    items: Vec<InlineItem>,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let root_style = state.style(root);
    let font_size = root_style.font_size;
    let Some((min, max)) = root_style.text_fit.size_bounds(font_size, space.width) else {
        return format_scaled(state, root, space, items, 1.0, true, font_system);
    };
    let fits = |formatted: &FormattedContext| formatted.intrinsic_size[0] <= space.width;
    let (size, whole) = fitted_size(min, max, fits, |size| {
        let scale = size / font_size;
        format_scaled(state, root, space, items.clone(), scale, false, font_system)
    });
    if fits(&whole) || root_style.text_overflow == TextOverflow::Clip {
        return whole;
    }
    format_scaled(state, root, space, items, size / font_size, true, font_system)
}

fn compute_owner_spans(state: &MountedUiInstance, root: u32, items: &[InlineItem]) -> HashMap<u32, (usize, usize)> {
    let mut spans: HashMap<u32, (usize, usize)> = HashMap::new();
    for (idx, item) in items.iter().enumerate() {
        if !matches!(item, InlineItem::Text { .. } | InlineItem::Box { .. }) {
            continue;
        }
        for owner in item.effective_owners(state, root) {
            spans
                .entry(owner)
                .and_modify(|(first, last)| {
                    *first = (*first).min(idx);
                    *last = (*last).max(idx);
                })
                .or_insert((idx, idx));
        }
    }
    spans
}

fn format_scaled(
    state: &MountedUiInstance,
    root: u32,
    space: LineSpace<'_>,
    mut items: Vec<InlineItem>,
    scale: f32,
    elide: bool,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let width = space.width;
    let root_style = state.style(root);
    let default_line_height = root_style.line_height.resolve(root_style.font_size * scale);
    let owner_spans = compute_owner_spans(state, root, &items);
    let root_indent = super::super::layout::resolve_text_indent(root_style, width) * scale;
    let root_rtl = super::super::layout::text_direction(root_style) == Direction::Rtl;
    let mut first_line = LineBox::empty(width);
    if root_indent != 0.0 {
        if root_rtl {
            first_line.rtl_indent = root_indent;
        } else {
            first_line.width = root_indent;
        }
    }
    let mut formatter = Formatter {
        state,
        root,
        width,
        container_height: space.container_height,
        breaks: BreakPolicy::resolve(root_style.white_space, root_style.overflow_wrap, root_style.word_break),
        default_line_height,
        scale,
        elide,
        lines: vec![first_line],
        glyphs: Vec::new(),
        boxes: Vec::new(),
        owner_spans,
        opened_owners: HashSet::new(),
        applied_edges: HashMap::new(),
        empty_fragments: Vec::new(),
        floats: space.floats,
        line_top: 0.0,
    };
    formatter.fit_line_to_floats();

    let mut cursor = 0;
    let mut prev_owners: Option<Vec<u32>> = None;
    while cursor < items.len() {
        match &items[cursor] {
            InlineItem::Break { node, owners } => {
                formatter.place_break(*node, owners);
                prev_owners = None;
                cursor += 1;
            }
            InlineItem::Box { .. } => {
                let cluster_end = find_glued_cluster_end(state, root, &items, cursor);
                let allow_before = prev_owners
                    .as_deref()
                    .is_none_or(|prev| can_wrap_between(state, root, prev, item_owners(&items[cursor])));
                formatter.place_glued_cluster(&mut items, cursor, cluster_end, allow_before, font_system);
                prev_owners = Some(item_owners(&items[cluster_end - 1]).to_vec());
                cursor = cluster_end;
            }
            InlineItem::Text { .. } | InlineItem::Wbr { .. } => {
                let start = cursor;
                while cursor < items.len() && matches!(items[cursor], InlineItem::Text { .. } | InlineItem::Wbr { .. })
                {
                    cursor += 1;
                }
                if let Some(glued_start) = find_glued_tail_start(state, root, &items, start, cursor) {
                    if glued_start > start {
                        let allow_before = prev_owners
                            .as_deref()
                            .is_none_or(|prev| can_wrap_between(state, root, prev, item_owners(&items[start])));
                        formatter.place_text_group(
                            &mut items[start..glued_start],
                            start,
                            true,
                            allow_before,
                            font_system,
                        );
                        prev_owners = Some(item_owners(&items[glued_start - 1]).to_vec());
                    }
                    let cluster_end = find_glued_cluster_end(state, root, &items, glued_start);
                    let allow_before = prev_owners
                        .as_deref()
                        .is_none_or(|prev| can_wrap_between(state, root, prev, item_owners(&items[glued_start])));
                    formatter.place_glued_cluster(&mut items, glued_start, cluster_end, allow_before, font_system);
                    prev_owners = Some(item_owners(&items[cluster_end - 1]).to_vec());
                    cursor = cluster_end;
                } else {
                    let followed_by_box = matches!(items.get(cursor), Some(InlineItem::Box { .. }));
                    let allow_before = prev_owners
                        .as_deref()
                        .is_none_or(|prev| can_wrap_between(state, root, prev, item_owners(&items[start])));
                    formatter.place_text_group(
                        &mut items[start..cursor],
                        start,
                        followed_by_box,
                        allow_before,
                        font_system,
                    );
                    prev_owners = Some(item_owners(&items[cursor - 1]).to_vec());
                }
            }
        }
    }

    LineResolver {
        state: formatter.state,
        root: formatter.root,
        width: formatter.width,
        container_height: formatter.container_height,
        default_line_height: formatter.default_line_height,
        scale: formatter.scale,
        lines: formatter.lines,
        glyphs: formatter.glyphs,
        boxes: formatter.boxes,
        applied_edges: formatter.applied_edges,
        empty_fragments: formatter.empty_fragments,
    }
    .finish(font_system)
}

impl Formatter<'_> {
    pub(super) fn owner_edge(&self, owner: u32) -> OwnerEdgeInsets {
        owner_edges(self.state.style(owner), self.width)
    }

    fn record_applied_edge(&mut self, owner: u32, line: usize, left_bp: f32, right_bp: f32) {
        self.applied_edges
            .entry((owner, line))
            .and_modify(|(l, r)| {
                *l = l.max(left_bp);
                *r = r.max(right_bp);
            })
            .or_insert((left_bp, right_bp));
    }

    fn edge_run_summary(
        &self,
        owners: &[u32],
        start_idx: usize,
        end_idx: usize,
        mark_opening: bool,
    ) -> (f32, f32, f32, f32, f32, f32) {
        let (mut lead_margin, mut lead_bp, mut tail_bp, mut tail_margin) = (0.0, 0.0, 0.0, 0.0);
        let (mut clone_left, mut clone_right) = (0.0, 0.0);
        for &owner in owners {
            let edge = self.owner_edge(owner);
            let opens_here = mark_opening
                && !self.opened_owners.contains(&owner)
                && self
                    .owner_spans
                    .get(&owner)
                    .is_some_and(|&(first, _)| first >= start_idx);
            let closes_here = self.owner_spans.get(&owner).is_some_and(|&(_, last)| last <= end_idx);
            if opens_here {
                lead_margin += edge.margin_left;
                lead_bp += edge.bp_left;
            }
            if closes_here {
                tail_bp += edge.bp_right;
                tail_margin += edge.margin_right;
            }
            if edge.clone_breaks {
                clone_left += edge.bp_left;
                clone_right += edge.bp_right;
            }
        }
        (lead_margin, lead_bp, tail_bp, tail_margin, clone_left, clone_right)
    }

    fn record_line_owner_edges(&mut self, owners: &[u32], line: usize, span: LineEdgeSpan) -> (f32, f32, f32, f32) {
        let (mut left_margin, mut left_bp, mut right_bp, mut right_margin) = (0.0, 0.0, 0.0, 0.0);
        for &owner in owners {
            let edge = self.owner_edge(owner);
            let opens_now = span.is_first_line
                && span.mark_opening
                && !self.opened_owners.contains(&owner)
                && self
                    .owner_spans
                    .get(&owner)
                    .is_some_and(|&(first, _)| first >= span.start_idx);
            let closes_now = span.is_last_line
                && self
                    .owner_spans
                    .get(&owner)
                    .is_some_and(|&(_, last)| last <= span.end_idx);
            let line_left_bp = if opens_now || edge.clone_breaks {
                edge.bp_left
            } else {
                0.0
            };
            let line_right_bp = if closes_now || edge.clone_breaks {
                edge.bp_right
            } else {
                0.0
            };
            if opens_now {
                left_margin += edge.margin_left;
                self.opened_owners.insert(owner);
            }
            left_bp += line_left_bp;
            right_bp += line_right_bp;
            if closes_now {
                right_margin += edge.margin_right;
            }
            self.record_applied_edge(owner, line, line_left_bp, line_right_bp);
        }
        (left_margin, left_bp, right_bp, right_margin)
    }

    pub(super) fn place_break(&mut self, node: u32, owners: &[u32]) {
        let p_style = parent_style(self.state, self.root, owners, node, None);
        let style = self.state.style(node);
        let br_lh = style
            .line_height
            .resolve(style.font_size * self.scale)
            .max(p_style.line_height.resolve(p_style.font_size * self.scale));
        let line = self.current_line_mut();
        line.min_height = line.min_height.max(br_lh);
        line.has_content = true;
        line.forced_break = true;
        self.start_line();
    }

    pub(super) fn place_box(
        &mut self,
        global_idx: usize,
        node: u32,
        owners: &[u32],
        [width, height]: [f32; 2],
        baseline: Option<f32>,
        allow_leading_break: bool,
    ) {
        let eff_owners = effective_owners(self.state, self.root, self.root, owners);
        let metrics = super::edges::box_metrics(self.state, node, [width, height], baseline, self.width);
        let (lead_m, lead_bp, tail_bp, tail_m, _, _) = self.edge_run_summary(&eff_owners, global_idx, global_idx, true);
        let total_w = lead_m + lead_bp + metrics.margin_left + width + metrics.margin_right + tail_bp + tail_m;
        if allow_leading_break && self.current_line().has_content && total_w > self.remaining_width() {
            self.start_line();
        }
        let line = self.lines.len() - 1;
        let (lm, lbp, rbp, rm) = self.record_line_owner_edges(
            &eff_owners,
            line,
            LineEdgeSpan {
                start_idx: global_idx,
                end_idx: global_idx,
                is_first_line: true,
                is_last_line: true,
                mark_opening: true,
            },
        );
        let x = self.current_line().width + lm + lbp + metrics.margin_left;
        self.current_line_mut().width = x + width + metrics.margin_right + rbp + rm;
        self.current_line_mut().has_content = true;

        let style = self.state.style(node);
        let p_style = parent_style(self.state, self.root, owners, node, None);
        let self_lh = style.line_height.resolve(style.font_size * self.scale);
        // The box aligns against the inline box it is in, which itself
        // sits where its own alignment puts it.
        let top_rel = chain_baseline_shift(self.state, self.root, owners, None, self.scale)
            .ok()
            .and_then(|shift| {
                baseline_relative_top(
                    style.vertical_align,
                    metrics.outer_height,
                    metrics.baseline_offset,
                    self_lh,
                    font_box(self.state, p_style, self.scale),
                )
                .map(|top| top + shift)
            });
        self.boxes.push(PlacedBox {
            node,
            owners: eff_owners,
            line,
            rect: Rect {
                x,
                y: 0.0,
                width,
                height,
            },
            metrics,
            vertical_align: style.vertical_align,
            top_rel,
        });
    }

    pub(super) fn place_text_group(
        &mut self,
        items: &mut [InlineItem],
        global_start: usize,
        followed_by_box: bool,
        allow_leading_break: bool,
        font_system: &mut FontSystem,
    ) {
        prepare_text_items(
            self.state,
            items,
            InlinePreparation {
                starts_after_content: self.current_line().has_content,
                preserve_trailing_space: followed_by_box,
            },
        );
        let has_edges = items.iter().any(|item| {
            item.effective_owners(self.state, self.root)
                .into_iter()
                .any(|owner| self.owner_edge(owner).has_horizontal())
        });
        if !has_edges {
            self.place_unified_text_group(items, allow_leading_break, font_system);
            return;
        }
        let mut idx = 0;
        while idx < items.len() {
            let owners = items[idx].effective_owners(self.state, self.root);
            let mut end = idx + 1;
            while end < items.len() && items[end].effective_owners(self.state, self.root) == owners {
                end += 1;
            }
            let slice_allow_break = if idx == 0 {
                allow_leading_break
            } else {
                can_wrap_between(
                    self.state,
                    self.root,
                    item_owners(&items[idx - 1]),
                    item_owners(&items[idx]),
                )
            };
            self.place_edged_slice(
                &mut items[idx..end],
                &owners,
                global_start + idx,
                global_start + end - 1,
                slice_allow_break,
                font_system,
            );
            idx = end;
        }
    }

    fn push_shaped_lines(&mut self, items: &[InlineItem], lines: Vec<ShapedLine>) {
        let mut prev_source = None;
        for (line_offset, shaped_line) in lines.into_iter().enumerate() {
            if line_offset > 0 {
                if prev_source.is_some_and(|prev| prev != shaped_line.source_line) {
                    self.current_line_mut().forced_break = true;
                }
                self.start_line();
            }
            prev_source = Some(shaped_line.source_line);
            self.push_shaped_line(items, shaped_line, 0.0, 0.0);
        }
    }

    fn place_unified_text_group(
        &mut self,
        items: &[InlineItem],
        allow_leading_break: bool,
        font_system: &mut FontSystem,
    ) {
        let mut shape = self.shape_items(items, self.remaining_width(), font_system);
        let overflows_single =
            shape.lines.len() == 1 && shaped_line_width(&shape.lines[0]) > self.remaining_width() + 0.01;
        if allow_leading_break && self.current_line().has_content && (wrapped(&shape) || overflows_single) {
            self.start_line();
            shape = self.shape_items(items, self.line_width(), font_system);
        }
        if shape.lines.is_empty() {
            if items
                .iter()
                .any(|item| prepared_of(item).is_some_and(|text| !text.is_empty()))
            {
                let lh = max_item_line_height(self.state, items, self.scale);
                let line = self.current_line_mut();
                line.min_height = line.min_height.max(lh);
                line.has_content = true;
            }
            return;
        }
        let mut items = std::borrow::Cow::Borrowed(items);
        // Beside floats each line has a width of its own, so the text is
        // broken one line at a time until a line clears them.
        while shape.lines.len() > 1
            && (self.remaining_width() < self.line_width() || self.floats.is_some())
            && let Some((_, mut tail)) = split_items_after_line(&items, &shape.lines[0])
        {
            let mut lines = shape.lines.into_iter();
            let first = lines.next().expect("shape has lines");
            let next_source = lines.next().map(|line| line.source_line);
            let first_source = first.source_line;
            self.push_shaped_line(&items, first, 0.0, 0.0);
            if next_source.is_some_and(|next| next != first_source) {
                self.current_line_mut().forced_break = true;
            }
            trim_leading_space(&mut tail);
            if tail.is_empty() {
                return;
            }
            self.start_line();
            shape = self.shape_items(&tail, self.line_width(), font_system);
            items = std::borrow::Cow::Owned(tail);
        }
        self.push_shaped_lines(&items, shape.lines);
    }

    fn place_edged_slice(
        &mut self,
        slice: &mut [InlineItem],
        owners: &[u32],
        global_start: usize,
        global_end: usize,
        allow_leading_break: bool,
        font_system: &mut FontSystem,
    ) {
        let any_text = slice
            .iter()
            .any(|item| prepared_of(item).is_some_and(|text| !text.is_empty()));
        if !any_text {
            let (lm, lbp, rbp, rm, _, _) = self.edge_run_summary(owners, global_start, global_end, true);
            if lm + lbp + rbp + rm > 0.0 {
                let total = lm + lbp + rbp + rm;
                if allow_leading_break && self.current_line().has_content && total > self.remaining_width() {
                    self.start_line();
                }
                let line = self.lines.len() - 1;
                let (m_l, b_l, b_r, m_r) = self.record_line_owner_edges(
                    owners,
                    line,
                    LineEdgeSpan {
                        start_idx: global_start,
                        end_idx: global_end,
                        is_first_line: true,
                        is_last_line: true,
                        mark_opening: true,
                    },
                );
                let x = self.current_line().width + m_l;
                self.current_line_mut().width = x + b_l + b_r + m_r;
                self.current_line_mut().has_content = true;
                self.current_line_mut().min_height = self.current_line().min_height.max(self.default_line_height);
                for &owner in owners {
                    self.empty_fragments.push((
                        owner,
                        line,
                        Rect {
                            x: x + b_l,
                            y: 0.0,
                            width: 0.0,
                            height: self.default_line_height,
                        },
                    ));
                }
            }
            return;
        }

        let mut remaining_owned: Vec<InlineItem> = slice.to_vec();
        let mut is_first_piece = true;
        loop {
            let (lead_m, lead_bp, tail_bp, tail_m, clone_l, clone_r) =
                self.edge_run_summary(owners, global_start, global_end, is_first_piece);
            if self.current_line().has_content {
                let first_lead = if is_first_piece { lead_m + lead_bp } else { clone_l };
                let avail_no_close = (self.remaining_width() - first_lead - clone_r).max(0.0);
                let probe = self.shape_items(&remaining_owned, avail_no_close, font_system);
                let can_break = allow_leading_break || !is_first_piece;
                if probe.lines.len() == 1 {
                    let w0 = shaped_line_width(&probe.lines[0]);
                    if !can_break || first_lead + w0 + tail_bp + tail_m <= self.remaining_width() {
                        let line = self.lines.len() - 1;
                        let (m_l, b_l, b_r, m_r) = self.record_line_owner_edges(
                            owners,
                            line,
                            LineEdgeSpan {
                                start_idx: global_start,
                                end_idx: global_end,
                                is_first_line: is_first_piece,
                                is_last_line: true,
                                mark_opening: is_first_piece,
                            },
                        );
                        let line = probe.lines.into_iter().next().unwrap();
                        self.push_shaped_line(&remaining_owned, line, m_l + b_l, b_r + m_r);
                        break;
                    }
                    self.start_line();
                    trim_leading_space(&mut remaining_owned);
                } else if probe.lines.first().is_some_and(|l| {
                    !can_break || (!l.glyphs.is_empty() && shaped_line_width(l) <= avail_no_close + 0.01)
                }) {
                    let first_line = probe.lines.into_iter().next().unwrap();
                    if let Some((head, mut tail)) = split_items_after_line(&remaining_owned, &first_line) {
                        let line = self.lines.len() - 1;
                        let (m_l, b_l, b_r, m_r) = self.record_line_owner_edges(
                            owners,
                            line,
                            LineEdgeSpan {
                                start_idx: global_start,
                                end_idx: global_end,
                                is_first_line: is_first_piece,
                                is_last_line: false,
                                mark_opening: is_first_piece,
                            },
                        );
                        self.push_shaped_line(&head, first_line, m_l + b_l, b_r + m_r);
                        self.start_line();
                        trim_leading_space(&mut tail);
                        remaining_owned = tail;
                        is_first_piece = false;
                        if remaining_owned
                            .iter()
                            .all(|item| prepared_of(item).is_none_or(PreparedText::is_empty))
                        {
                            let close_line = self.lines.len() - 1;
                            self.record_line_owner_edges(
                                owners,
                                close_line,
                                LineEdgeSpan {
                                    start_idx: global_start,
                                    end_idx: global_end,
                                    is_first_line: false,
                                    is_last_line: true,
                                    mark_opening: false,
                                },
                            );
                            break;
                        }
                        continue;
                    }
                    if can_break {
                        self.start_line();
                        trim_leading_space(&mut remaining_owned);
                    }
                } else if can_break {
                    self.start_line();
                    trim_leading_space(&mut remaining_owned);
                }
            }

            let max_clone_w = (self.line_width() - clone_l - clone_r).max(0.0);
            let shape = self.shape_items(&remaining_owned, max_clone_w, font_system);
            let num_lines = shape.lines.len();
            if num_lines == 0 {
                break;
            }
            let mut prev_source_line = None;
            for (line_offset, shaped_line) in shape.lines.into_iter().enumerate() {
                if line_offset > 0 {
                    if prev_source_line.is_some_and(|prev| prev != shaped_line.source_line) {
                        self.current_line_mut().forced_break = true;
                    }
                    self.start_line();
                }
                prev_source_line = Some(shaped_line.source_line);
                let line = self.lines.len() - 1;
                let (m_l, b_l, b_r, m_r) = self.record_line_owner_edges(
                    owners,
                    line,
                    LineEdgeSpan {
                        start_idx: global_start,
                        end_idx: global_end,
                        is_first_line: is_first_piece && line_offset == 0,
                        is_last_line: line_offset + 1 == num_lines,
                        mark_opening: is_first_piece,
                    },
                );
                self.push_shaped_line(&remaining_owned, shaped_line, m_l + b_l, b_r + m_r);
            }
            break;
        }
    }

    fn push_shaped_line(&mut self, items: &[InlineItem], shaped_line: ShapedLine, shift_x: f32, extra_after: f32) {
        let line = self.lines.len() - 1;
        let base_x = self.current_line().width + shift_x;
        let line_width = shaped_line_width(&shaped_line);
        self.current_line_mut().width = base_x + line_width + extra_after;
        self.current_line_mut().has_content = true;
        let min_lh = shaped_line.line_height.max(self.default_line_height);
        self.current_line_mut().min_height = self.current_line().min_height.max(min_lh);

        let line_span_ascent = shaped_line.y - shaped_line.top;
        let line_span_descent = (shaped_line.line_height - line_span_ascent).max(0.0);
        let source_line = shaped_line.source_line;
        let line_rtl = shaped_line.rtl;
        // What each item's glyphs share: where its inline boxes put its
        // baseline and how far its font's content area reaches.
        let mut item_metrics: Option<(usize, Result<f32, VerticalAlign>, [f32; 2])> = None;
        for mut glyph in shaped_line.glyphs {
            let item_idx = glyph.metadata;
            glyph.metadata = 0;
            let (node, raw_owners, pseudo, item_text) = match items.get(item_idx) {
                Some(InlineItem::Text {
                    node,
                    owners,
                    pseudo,
                    text,
                }) => (*node, owners.clone(), *pseudo, Some(text.source())),
                _ => continue,
            };
            let is_word_separator = item_text
                .and_then(|s| s.get(glyph.source_start..glyph.source_end))
                .is_some_and(|s| !s.is_empty() && s.chars().all(is_inline_word_separator));
            let item_own_style = item_style(self.state, node, pseudo);
            let underline_offset =
                super::super::layout::resolve_underline_offset(item_own_style, item_own_style.font_size * self.scale);
            let (shift, content) = match item_metrics {
                Some((index, shift, content)) if index == item_idx => (shift, content),
                _ => {
                    let shift = chain_baseline_shift(
                        self.state,
                        self.root,
                        &raw_owners,
                        pseudo.map(|slot| (node, slot)),
                        self.scale,
                    );
                    let font = font_box(self.state, item_own_style, self.scale);
                    item_metrics = Some((item_idx, shift, [font.ascent, font.descent]));
                    (shift, [font.ascent, font.descent])
                }
            };
            let (delta_y, vertical_align) = match shift {
                Ok(shift) => (Some(shift), VerticalAlign::Baseline),
                Err(align) => (None, align),
            };
            let y_offset_from_baseline = glyph.y - shaped_line.y;
            glyph.layout_x += base_x;
            glyph.x += base_x;
            self.glyphs.push(PlacedGlyph {
                node,
                owners: raw_owners,
                line,
                source_line,
                line_rtl,
                baseline: 0.0,
                y_offset_from_baseline,
                span_ascent: line_span_ascent,
                span_descent: line_span_descent,
                content_ascent: content[0],
                content_descent: content[1],
                vertical_align,
                delta_y,
                is_word_separator,
                underline_offset,
                glyph,
            });
        }
    }

    pub(super) fn shape_items(&self, items: &[InlineItem], width: f32, font_system: &mut FontSystem) -> ShapedText {
        #[cfg(any(test, feature = "test-support"))]
        for item in items {
            if let InlineItem::Text { node, .. } = item {
                crate::test_support::record(crate::test_support::Work::Shape(*node));
            }
        }
        let has_text = items
            .iter()
            .any(|item| matches!(item, InlineItem::Text { text, .. } if !text.is_empty()));
        if !has_text {
            return ShapedText {
                lines: Vec::new(),
                width: 0.0,
                height: 0.0,
                stroke_width: 0.0,
                sdf: false,
                ranges: Vec::new(),
            };
        }
        let wbr_text = PreparedText::verbatim("\u{200B}");
        let spans: Vec<RichSpan<'_>> = items
            .iter()
            .enumerate()
            .filter_map(|(item_idx, item)| match item {
                InlineItem::Text { node, pseudo, text, .. } => {
                    if text.is_empty() {
                        return None;
                    }
                    let style = item_style(self.state, *node, *pseudo);
                    let font_size = style.font_size * self.scale;
                    Some(RichSpan {
                        span: ShapingSpan {
                            text,
                            family: Some(style.font_family.as_str()),
                            font_size,
                            line_height: style.line_height.resolve(font_size),
                            weight: style.font_weight,
                            style: font_style(style),
                            letter_spacing: style.letter_spacing.resolve(),
                            word_spacing: style.word_spacing.resolve(),
                            metadata: item_idx,
                        },
                        white_space: style.white_space,
                        word_break: style.word_break,
                        overflow_wrap: style.overflow_wrap,
                        direction: style.direction,
                        unicode_bidi: style.unicode_bidi,
                        underline_offset: super::super::layout::resolve_underline_offset(style, font_size),
                    })
                }
                InlineItem::Wbr { node, .. } => {
                    let style = self.state.style(*node);
                    let font_size = style.font_size * self.scale;
                    Some(RichSpan {
                        span: ShapingSpan {
                            text: &wbr_text,
                            family: None,
                            font_size,
                            line_height: style.line_height.resolve(font_size),
                            weight: style.font_weight,
                            style: font_style(style),
                            letter_spacing: 0.0,
                            word_spacing: 0.0,
                            metadata: item_idx,
                        },
                        white_space: style.white_space,
                        word_break: style.word_break,
                        overflow_wrap: style.overflow_wrap,
                        direction: style.direction,
                        unicode_bidi: style.unicode_bidi,
                        underline_offset: None,
                    })
                }
                InlineItem::Break { .. } | InlineItem::Box { .. } => None,
            })
            .collect();
        let root_style = self.state.style(self.root);
        let root_size = root_style.font_size * self.scale;
        let mut shaper = TextShaper::new(font_system, root_size, root_style.line_height.resolve(root_size));
        let overflow = self.line_overflow(width);
        let all_no_wrap = self.breaks.breaks == LineBreaks::None
            || items
                .iter()
                .all(|item| !item_wraps_internally(self.state, self.root, item));
        let width = if all_no_wrap { f32::INFINITY } else { width.max(0.0) };
        let mut shaped = shaper.shape_rich_styled(
            font_system,
            &spans,
            RichShapingOptions {
                breaks: self.breaks,
                direction: super::super::layout::text_direction(root_style),
                overflow,
                text_align: TextAlign::Left,
                text_indent: 0.0,
            },
            width,
        );
        for line in &mut shaped.lines {
            if line.rtl {
                let min_x = line.glyphs.iter().map(|g| g.layout_x).fold(f32::INFINITY, f32::min);
                if min_x.is_finite() && min_x != 0.0 {
                    for g in &mut line.glyphs {
                        g.layout_x -= min_x;
                        g.x -= min_x;
                    }
                    for dec in &mut line.decorations {
                        dec.x -= min_x;
                    }
                }
            }
        }
        shaped
    }

    fn line_overflow(&self, width: f32) -> LineOverflow {
        if !self.elide {
            return LineOverflow::Clip;
        }
        let style = self.state.style(self.root);
        super::super::layout::line_overflow(style.text_overflow, style.overflow().x, width)
    }

    pub(super) fn start_line(&mut self) {
        if self.floats.is_some() {
            self.line_top += self.expected_height(self.lines.len() - 1);
        }
        self.lines.push(LineBox::empty(self.width));
        self.fit_line_to_floats();
    }

    /// How tall line `index` is expected to be once its items are aligned:
    /// at least its own line height, and as tall as its tallest box.
    fn expected_height(&self, index: usize) -> f32 {
        let line = &self.lines[index];
        let text = if line.has_content {
            line.min_height.max(self.default_line_height)
        } else {
            line.min_height
        };
        self.boxes
            .iter()
            .filter(|placed| placed.line == index)
            .map(|placed| placed.metrics.outer_height)
            .fold(text, f32::max)
    }

    /// Shorten the current line to the stretch the floats beside it leave
    /// (CSS 2.1 §9.5); once a line is below every float, none of the lines
    /// after it are shortened either.
    fn fit_line_to_floats(&mut self) {
        let Some(floats) = self.floats else {
            return;
        };
        match floats(self.line_top, self.default_line_height) {
            Some([start, width]) => {
                let line = self.current_line_mut();
                line.start = start;
                line.avail = width;
            }
            None => self.floats = None,
        }
    }

    /// The width the current line is broken at.
    pub(super) fn line_width(&self) -> f32 {
        self.current_line().avail
    }

    pub(super) fn remaining_width(&self) -> f32 {
        let cur = self.current_line();
        (cur.avail - cur.rtl_indent - cur.width).max(0.0)
    }

    pub(super) fn current_line(&self) -> &LineBox {
        self.lines.last().expect("formatter always owns one line")
    }

    fn current_line_mut(&mut self) -> &mut LineBox {
        self.lines.last_mut().expect("formatter always owns one line")
    }
}

pub(super) fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}
