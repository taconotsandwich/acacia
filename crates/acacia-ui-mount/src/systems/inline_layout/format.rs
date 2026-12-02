use acacia_core::Rect;
use acacia_ui_style::{Direction, FontSizeFit, PseudoElement, TextAlign, TextOverflow};
use acacia_ui_text::{
    BreakPolicy, FontSystem, InlineFragment, InlinePreparation, LineBreaks, LineOverflow, PreparedText,
    RichShapingOptions, RichSpan, ShapedLine, ShapedText, ShapingSpan, TextShaper, fitted_size,
    prepare_inline_fragments,
};
use std::collections::{HashMap, HashSet};

use crate::mounted::MountedUiInstance;

use super::edges::{
    OwnerEdgeInsets, baseline_relative_top, effective_owners, item_style, owner_edges, parent_style,
    text_baseline_delta,
};
use super::lines::{LineBox, LineResolver, PlacedBox, PlacedGlyph};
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
    /// A box on the lines, at the size it takes there.
    Box {
        node: u32,
        owners: Vec<u32>,
        size: [f32; 2],
    },
}

impl InlineItem {
    fn effective_owners(&self, state: &MountedUiInstance, root: u32) -> Vec<u32> {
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

struct Formatter<'a> {
    state: &'a MountedUiInstance,
    root: u32,
    width: f32,
    breaks: BreakPolicy,
    default_line_height: f32,
    scale: f32,
    elide: bool,
    lines: Vec<LineBox>,
    glyphs: Vec<PlacedGlyph>,
    boxes: Vec<PlacedBox>,
    owner_spans: HashMap<u32, (usize, usize)>,
    opened_owners: HashSet<u32>,
    applied_edges: HashMap<(u32, usize), (f32, f32)>,
    empty_fragments: Vec<(u32, usize, Rect)>,
}

pub(super) fn format_context(
    state: &MountedUiInstance,
    root: u32,
    width: f32,
    items: Vec<InlineItem>,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let root_style = state.style(root);
    let font_size = root_style.font_size;
    let FontSizeFit::Range { min, max } = root_style.font_size_fit else {
        return format_scaled(state, root, width, items, 1.0, true, font_system);
    };
    if font_size <= 0.0 {
        return format_scaled(state, root, width, items, 1.0, true, font_system);
    }
    let fits = |formatted: &FormattedContext| formatted.intrinsic_size[0] <= width;
    let (size, whole) = fitted_size(min, max, fits, |size| {
        let scale = size / font_size;
        format_scaled(state, root, width, items.clone(), scale, false, font_system)
    });
    if fits(&whole) || root_style.text_overflow == TextOverflow::Clip {
        return whole;
    }
    format_scaled(state, root, width, items, size / font_size, true, font_system)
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
    width: f32,
    mut items: Vec<InlineItem>,
    scale: f32,
    elide: bool,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let root_style = state.style(root);
    let default_line_height = root_style.line_height.resolve(root_style.font_size * scale);
    let owner_spans = compute_owner_spans(state, root, &items);
    let root_indent = super::super::layout::resolve_text_indent(root_style, width) * scale;
    let root_rtl = super::super::layout::text_direction(root_style) == Direction::Rtl;
    let mut first_line = LineBox::empty();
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
    };

    let mut cursor = 0;
    while cursor < items.len() {
        match &items[cursor] {
            InlineItem::Box { node, owners, size } => {
                formatter.place_box(cursor, *node, owners, *size);
                cursor += 1;
            }
            InlineItem::Break { node, owners } => {
                formatter.place_break(*node, owners);
                cursor += 1;
            }
            InlineItem::Text { .. } | InlineItem::Wbr { .. } => {
                let start = cursor;
                while cursor < items.len() && matches!(items[cursor], InlineItem::Text { .. } | InlineItem::Wbr { .. })
                {
                    cursor += 1;
                }
                let followed_by_box = matches!(items.get(cursor), Some(InlineItem::Box { .. }));
                formatter.place_text_group(&mut items[start..cursor], start, followed_by_box, font_system);
            }
        }
    }

    LineResolver {
        state: formatter.state,
        root: formatter.root,
        width: formatter.width,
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
    fn owner_edge(&self, owner: u32) -> OwnerEdgeInsets {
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

    fn place_break(&mut self, node: u32, owners: &[u32]) {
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

    fn place_box(&mut self, global_idx: usize, node: u32, owners: &[u32], [width, height]: [f32; 2]) {
        let eff_owners = effective_owners(self.state, self.root, self.root, owners);
        let metrics = super::edges::box_metrics(self.state, node, [width, height], self.width);
        let (lead_m, lead_bp, tail_bp, tail_m, _, _) = self.edge_run_summary(&eff_owners, global_idx, global_idx, true);
        let total_w = lead_m + lead_bp + metrics.margin_left + width + metrics.margin_right + tail_bp + tail_m;
        if self.current_line().has_content && total_w > self.remaining_width() {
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
        let parent_fs = p_style.font_size * self.scale;
        let self_lh = style.line_height.resolve(style.font_size * self.scale);
        let top_rel = baseline_relative_top(
            style.vertical_align,
            metrics.outer_height,
            metrics.baseline_offset,
            self_lh,
            parent_fs,
        );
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

    fn place_text_group(
        &mut self,
        items: &mut [InlineItem],
        global_start: usize,
        followed_by_box: bool,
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
            self.place_unified_text_group(items, font_system);
            return;
        }
        let mut idx = 0;
        while idx < items.len() {
            let owners = items[idx].effective_owners(self.state, self.root);
            let mut end = idx + 1;
            while end < items.len() && items[end].effective_owners(self.state, self.root) == owners {
                end += 1;
            }
            self.place_edged_slice(
                &mut items[idx..end],
                &owners,
                global_start + idx,
                global_start + end - 1,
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

    fn place_unified_text_group(&mut self, items: &[InlineItem], font_system: &mut FontSystem) {
        let mut shape = self.shape_items(items, self.remaining_width(), font_system);
        if wrapped(&shape) && self.current_line().has_content {
            self.start_line();
            shape = self.shape_items(items, self.width, font_system);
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
        if shape.lines.len() > 1
            && self.remaining_width() < self.width
            && let Some((_, mut tail)) = split_items_after_line(items, &shape.lines[0])
        {
            let mut lines = shape.lines.into_iter();
            let first = lines.next().expect("shape has lines");
            let next_source = lines.next().map(|line| line.source_line);
            let first_source = first.source_line;
            self.push_shaped_line(items, first, 0.0, 0.0);
            if next_source.is_some_and(|next| next != first_source) {
                self.current_line_mut().forced_break = true;
            }
            trim_leading_space(&mut tail);
            if !tail.is_empty() {
                self.start_line();
                let rest = self.shape_items(&tail, self.width, font_system);
                self.push_shaped_lines(&tail, rest.lines);
            }
            return;
        }
        self.push_shaped_lines(items, shape.lines);
    }

    fn place_edged_slice(
        &mut self,
        slice: &mut [InlineItem],
        owners: &[u32],
        global_start: usize,
        global_end: usize,
        font_system: &mut FontSystem,
    ) {
        let any_text = slice
            .iter()
            .any(|item| prepared_of(item).is_some_and(|text| !text.is_empty()));
        if !any_text {
            let (lm, lbp, rbp, rm, _, _) = self.edge_run_summary(owners, global_start, global_end, true);
            if lm + lbp + rbp + rm > 0.0 {
                let total = lm + lbp + rbp + rm;
                if self.current_line().has_content && total > self.remaining_width() {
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
                if probe.lines.len() == 1 {
                    let w0 = shaped_line_width(&probe.lines[0]);
                    if first_lead + w0 + tail_bp + tail_m <= self.remaining_width() {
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
                } else if probe
                    .lines
                    .first()
                    .is_some_and(|l| !l.glyphs.is_empty() && shaped_line_width(l) <= avail_no_close + 0.01)
                {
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
                    self.start_line();
                    trim_leading_space(&mut remaining_owned);
                } else {
                    self.start_line();
                    trim_leading_space(&mut remaining_owned);
                }
            }

            let max_clone_w = (self.width - clone_l - clone_r).max(0.0);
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
            let va_owner = if pseudo.is_none() && self.state.dom().node(node).is_text() {
                raw_owners.last().copied().unwrap_or(self.root)
            } else {
                node
            };
            let va_style = item_style(self.state, va_owner, pseudo);
            let item_own_style = item_style(self.state, node, pseudo);
            let underline_offset =
                super::super::layout::resolve_underline_offset(item_own_style, item_own_style.font_size * self.scale);
            let p_style = parent_style(self.state, self.root, &raw_owners, va_owner, pseudo);
            let parent_fs = p_style.font_size * self.scale;
            let span_lh = va_style.line_height.resolve(va_style.font_size * self.scale);
            let delta_y = text_baseline_delta(
                va_style.vertical_align,
                line_span_ascent,
                line_span_descent,
                span_lh,
                parent_fs,
            );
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
                vertical_align: va_style.vertical_align,
                delta_y,
                is_word_separator,
                underline_offset,
                glyph,
            });
        }
    }

    fn shape_items(&self, items: &[InlineItem], width: f32, font_system: &mut FontSystem) -> ShapedText {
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
        let width = if self.breaks.breaks == LineBreaks::None {
            f32::INFINITY
        } else {
            width.max(0.0)
        };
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

    fn start_line(&mut self) {
        self.lines.push(LineBox::empty());
    }

    fn remaining_width(&self) -> f32 {
        let cur = self.current_line();
        (self.width - cur.rtl_indent - cur.width).max(0.0)
    }

    fn current_line(&self) -> &LineBox {
        self.lines.last().expect("formatter always owns one line")
    }

    fn current_line_mut(&mut self) -> &mut LineBox {
        self.lines.last_mut().expect("formatter always owns one line")
    }
}

fn split_items_after_line(items: &[InlineItem], line: &ShapedLine) -> Option<(Vec<InlineItem>, Vec<InlineItem>)> {
    let last_glyph = line.glyphs.last()?;
    let split_item = last_glyph.metadata;
    let mut head = items[..split_item].to_vec();
    let mut tail = Vec::new();
    if let Some(InlineItem::Text {
        node,
        owners,
        pseudo,
        text,
    }) = items.get(split_item)
    {
        let prep_split = text.prepared_offset(last_glyph.source_end);
        if prep_split > 0 {
            head.push(InlineItem::Text {
                node: *node,
                owners: owners.clone(),
                pseudo: *pseudo,
                text: text.slice_prepared(0..prep_split),
            });
        }
        if prep_split < text.as_str().len() {
            tail.push(InlineItem::Text {
                node: *node,
                owners: owners.clone(),
                pseudo: *pseudo,
                text: text.slice_prepared(prep_split..text.as_str().len()),
            });
        }
    }
    tail.extend(items[split_item + 1..].iter().cloned());
    Some((head, tail))
}

fn trim_leading_space(items: &mut Vec<InlineItem>) {
    while let Some(first) = items.first_mut() {
        match first {
            InlineItem::Text { text, .. } => {
                let s = text.as_str();
                let trimmed = s.trim_start_matches(' ');
                if trimmed.len() == s.len() {
                    break;
                }
                let start = s.len() - trimmed.len();
                *text = text.slice_prepared(start..s.len());
                if !text.is_empty() {
                    break;
                }
                items.remove(0);
            }
            InlineItem::Wbr { .. } => {
                items.remove(0);
            }
            _ => break,
        }
    }
}

fn prepare_text_items(state: &MountedUiInstance, items: &mut [InlineItem], options: InlinePreparation) {
    let prepared = {
        let fragments: Vec<InlineFragment<'_>> = items
            .iter()
            .filter_map(|item| {
                let InlineItem::Text { node, pseudo, text, .. } = item else {
                    return None;
                };
                let style = item_style(state, *node, *pseudo);
                Some(InlineFragment {
                    text: text.source(),
                    white_space: style.white_space,
                    text_transform: style.text_transform,
                })
            })
            .collect();
        prepare_inline_fragments(&fragments, options)
    };
    let mut prepared = prepared.into_iter();
    for item in items.iter_mut() {
        let InlineItem::Text { text, .. } = item else {
            continue;
        };
        let Some(next) = prepared.next() else {
            break;
        };
        *text = next;
    }
}

fn wrapped(shape: &ShapedText) -> bool {
    shape
        .lines
        .windows(2)
        .any(|pair| pair[0].source_line == pair[1].source_line)
}

fn prepared_of(item: &InlineItem) -> Option<&PreparedText> {
    match item {
        InlineItem::Text { text, .. } => Some(text),
        _ => None,
    }
}

fn max_item_line_height(state: &MountedUiInstance, items: &[InlineItem], scale: f32) -> f32 {
    items
        .iter()
        .filter_map(|item| match item {
            InlineItem::Text { node, pseudo, .. } => {
                let style = item_style(state, *node, *pseudo);
                Some(style.line_height.resolve(style.font_size * scale))
            }
            _ => None,
        })
        .fold(0.0, f32::max)
}

pub(super) fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}

fn is_inline_word_separator(ch: char) -> bool {
    matches!(
        ch,
        '\u{0020}' | '\u{00a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{1091f}'
    )
}
