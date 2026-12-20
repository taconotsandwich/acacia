use acacia_core::Rect;
use acacia_text::{
    BreakPolicy, FontSystem, InlinePreparation, LineBreaks, LineOverflow, PreparedText, RichShapingOptions, RichSpan,
    ShapedLine, ShapedText, ShapingSpan, TextShaper, fitted_size,
};
use acacia_text::{Direction, TextAlign};
use acacia_ui_style::{PseudoElement, TextOverflow, VerticalAlign};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::mounted::MountedUIInstance;

use super::bidi::BidiText;
use super::edges::{
    EdgeFlags, OwnerEdgeInsets, baseline_relative_top, box_style, chain_baseline_shift, effective_owners, font_box,
    item_style, owner_edges, parent_style,
};
use super::lines::{EmptyFragment, LineBox, LineResolver, PlacedBox, PlacedGlyph};
use super::pieces::{ShapingRun, piece_end};
use super::wrapping::{
    can_wrap_between, find_glued_cluster_end, find_glued_tail_start, is_inline_word_separator, item_owners,
    item_wraps_internally, max_item_line_height, prepare_text_items, prepared_of, split_items_after_line,
    trim_leading_space, wrapped,
};
use crate::systems::geometry::stacking::BoxKey;
use crate::systems::layout::font_style;

#[derive(Clone, Default)]
pub struct FormattedContext {
    pub(super) intrinsic_size: [f32; 2],
    pub(super) first_baseline: Option<f32>,
    pub(super) last_baseline: Option<f32>,
    pub(super) node_boxes: HashMap<u32, Rect>,
    pub fragments: HashMap<u32, Vec<Rect>>,
    pub shapes: HashMap<u32, ShapedText>,
    /// The per-line border boxes of the inline box each `::before` or
    /// `::after` of an element forms in these lines, in line order.
    pub(super) generated_fragments: HashMap<(u32, PseudoElement), Vec<Rect>>,
    /// The placed border box of each atomic inline `::before`/`::after`
    /// generated box on these lines.
    pub(super) generated_boxes: HashMap<(u32, PseudoElement), Rect>,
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
        pseudo: Option<PseudoElement>,
        owners: Vec<u32>,
        size: [f32; 2],
        baseline: Option<f32>,
    },
}

impl InlineItem {
    pub(super) fn effective_owners(&self, state: &MountedUIInstance, root: u32) -> Vec<BoxKey> {
        match self {
            Self::Text {
                node, owners, pseudo, ..
            } => effective_owners(state, root, *node, owners, *pseudo),
            Self::Break { node, owners } | Self::Wbr { node, owners } => {
                effective_owners(state, root, *node, owners, None)
            }
            Self::Box { owners, .. } => effective_owners(state, root, root, owners, None),
        }
    }
}

pub(super) struct LineEdgeSpan {
    pub(super) start_idx: usize,
    pub(super) end_idx: usize,
    pub(super) is_first_line: bool,
    pub(super) is_last_line: bool,
    pub(super) mark_opening: bool,
}

pub(super) struct Formatter<'a> {
    pub(super) state: &'a MountedUIInstance,
    pub(super) root: u32,
    pub(super) width: f32,
    /// How far past its width a line may run before it breaks.
    slack: f32,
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
    pub(super) owner_spans: HashMap<BoxKey, (usize, usize)>,
    pub(super) opened_owners: HashSet<BoxKey>,
    pub(super) applied_edges: HashMap<(BoxKey, usize), EdgeFlags>,
    pub(super) empty_fragments: Vec<EmptyFragment>,
    /// The embedding levels of the context's text, or `None` when all of
    /// it lays out left to right in source order.
    pub(super) bidi: Option<&'a BidiText>,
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

/// Where a context's lines go: the width they are aligned in and their
/// percentages resolve against, how much further they may reach before they
/// break, the definite height percentages on them resolve against (infinite
/// when there is none), and the floats beside them.
#[derive(Clone, Copy)]
pub(super) struct LineSpace<'f> {
    pub(super) width: f32,
    /// How far past `width` a line may run before it breaks: zero, but for
    /// a box as wide as a measure of its lines found them, whose lines break
    /// where that measure broke them (see `cache::break_width`).
    pub(super) slack: f32,
    pub(super) container_height: f32,
    pub(super) floats: Option<FloatBands<'f>>,
}

pub(super) fn format_context(
    state: &MountedUIInstance,
    root: u32,
    space: LineSpace<'_>,
    items: Vec<InlineItem>,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let root_style = state.style(root);
    let font_size = root_style.font_size;
    let bidi = BidiText::resolve(state, root, &items);
    let bidi = bidi.as_ref();
    let Some((min, max)) = root_style.text_fit.size_bounds(font_size, space.width) else {
        return format_scaled(state, root, space, items, bidi, 1.0, true, font_system);
    };
    let fits = |formatted: &FormattedContext| formatted.intrinsic_size[0] <= space.width + space.slack;
    let (size, whole) = fitted_size(min, max, fits, |size| {
        let scale = size / font_size;
        format_scaled(state, root, space, items.clone(), bidi, scale, false, font_system)
    });
    if fits(&whole) || root_style.text_overflow == TextOverflow::Clip {
        return whole;
    }
    format_scaled(state, root, space, items, bidi, size / font_size, true, font_system)
}

fn compute_owner_spans(state: &MountedUIInstance, root: u32, items: &[InlineItem]) -> HashMap<BoxKey, (usize, usize)> {
    let mut spans: HashMap<BoxKey, (usize, usize)> = HashMap::new();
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

#[allow(clippy::too_many_arguments)]
fn format_scaled(
    state: &MountedUIInstance,
    root: u32,
    space: LineSpace<'_>,
    mut items: Vec<InlineItem>,
    bidi: Option<&BidiText>,
    scale: f32,
    elide: bool,
    font_system: &mut FontSystem,
) -> FormattedContext {
    let width = space.width;
    let root_style = state.style(root);
    let default_line_height = state.view().line_height(root_style, root_style.font_size * scale);
    let owner_spans = compute_owner_spans(state, root, &items);
    let root_indent = super::super::layout::resolve_text_indent(root_style, width) * scale;
    let root_rtl = super::super::layout::text_direction(root_style) == Direction::Rtl;
    let mut first_line = LineBox::empty(width);
    if root_indent != 0.0 {
        if root_rtl {
            first_line.rtl_indent = root_indent;
        } else {
            first_line.width = root_indent;
            first_line.indent = root_indent;
        }
    }
    let mut formatter = Formatter {
        state,
        root,
        width,
        slack: space.slack,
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
        bidi,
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
        bidi: formatter.bidi,
        parts: HashMap::new(),
    }
    .finish(font_system)
}

impl Formatter<'_> {
    pub(super) fn owner_edge(&self, owner: BoxKey) -> OwnerEdgeInsets {
        owner_edges(box_style(self.state, owner), self.width)
    }

    fn record_applied_edge(&mut self, owner: BoxKey, line: usize, opens: bool, closes: bool) {
        let flags = self.applied_edges.entry((owner, line)).or_default();
        flags.opens |= opens;
        flags.closes |= closes;
    }

    /// The edges the items `start_idx..=end_idx`, which are in `owners`,
    /// take before and after them on a line: the margin and border and
    /// padding of the boxes they open and of those they close, and the
    /// border and padding every line of a cloning box takes on each side.
    /// Each box opens on its start side and closes on its end side; the
    /// lines take them in source order, and reordering puts them on the
    /// sides they are drawn on.
    pub(super) fn edge_run_summary(
        &self,
        owners: &[BoxKey],
        start_idx: usize,
        end_idx: usize,
        mark_opening: bool,
    ) -> (f32, f32, f32, f32, f32, f32) {
        let (mut lead_margin, mut lead_bp, mut tail_bp, mut tail_margin) = (0.0, 0.0, 0.0, 0.0);
        let (mut clone_start, mut clone_end) = (0.0, 0.0);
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
                lead_margin += edge.start().margin;
                lead_bp += edge.start().bp;
            }
            if closes_here {
                tail_bp += edge.end().bp;
                tail_margin += edge.end().margin;
            }
            if edge.clone_breaks {
                clone_start += edge.start().bp;
                clone_end += edge.end().bp;
            }
        }
        (lead_margin, lead_bp, tail_bp, tail_margin, clone_start, clone_end)
    }

    pub(super) fn record_line_owner_edges(
        &mut self,
        owners: &[BoxKey],
        line: usize,
        span: LineEdgeSpan,
    ) -> (f32, f32, f32, f32) {
        let (mut lead_margin, mut lead_bp, mut tail_bp, mut tail_margin) = (0.0, 0.0, 0.0, 0.0);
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
            if opens_now || edge.clone_breaks {
                lead_bp += edge.start().bp;
            }
            if closes_now || edge.clone_breaks {
                tail_bp += edge.end().bp;
            }
            if opens_now {
                lead_margin += edge.start().margin;
                self.opened_owners.insert(owner);
            }
            if closes_now {
                tail_margin += edge.end().margin;
            }
            self.record_applied_edge(owner, line, opens_now, closes_now);
        }
        (lead_margin, lead_bp, tail_bp, tail_margin)
    }

    pub(super) fn place_break(&mut self, node: u32, owners: &[u32]) {
        let p_style = parent_style(self.state, self.root, owners, node, None);
        let style = self.state.style(node);
        let view = self.state.view();
        let br_lh = view
            .line_height(style, style.font_size * self.scale)
            .max(view.line_height(p_style, p_style.font_size * self.scale));
        let line = self.current_line_mut();
        line.min_height = line.min_height.max(br_lh);
        line.has_content = true;
        line.forced_break = true;
        self.start_line();
    }

    pub(super) fn place_box(
        &mut self,
        global_idx: usize,
        key: BoxKey,
        owners: &[u32],
        [width, height]: [f32; 2],
        baseline: Option<f32>,
        allow_leading_break: bool,
    ) {
        let (node, pseudo) = match key {
            BoxKey::Element(node) => (node, None),
            BoxKey::Generated { owner, slot } => (owner, Some(slot)),
        };
        let style = item_style(self.state, node, pseudo);
        let eff_owners = effective_owners(self.state, self.root, self.root, owners, None);
        let metrics = super::edges::box_metrics(style, [width, height], baseline, self.width);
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

        let p_style = parent_style(self.state, self.root, owners, node, pseudo);
        let self_lh = self.state.view().line_height(style, style.font_size * self.scale);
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
            pseudo,
            owners: eff_owners,
            at: self.bidi.map_or(0, |bidi| bidi.mark_offset(key)),
            visual: None,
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
        let runs = self.shaping_runs(items);
        if piece_end(&runs, 0) == runs.len() && runs.first().is_none_or(ShapingRun::unedged) {
            self.place_unified_text_group(items, allow_leading_break, font_system);
            return;
        }
        self.place_pieces(items, &runs, global_start, allow_leading_break, font_system);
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
        let mut items = Cow::Borrowed(items);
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
            items = Cow::Owned(tail);
        }
        self.push_shaped_lines(&items, shape.lines);
    }

    pub(super) fn push_shaped_line(
        &mut self,
        items: &[InlineItem],
        shaped_line: ShapedLine,
        shift_x: f32,
        extra_after: f32,
    ) {
        let line = self.lines.len() - 1;
        let base_x = self.current_line().width + shift_x;
        let line_width = shaped_line_width(&shaped_line);
        self.current_line_mut().width = base_x + line_width + extra_after;
        self.current_line_mut().has_content = true;
        let min_lh = shaped_line.line_height.max(self.default_line_height);
        self.current_line_mut().min_height = self.current_line().min_height.max(min_lh);

        // The text's content area on whole device pixels, as the strut's is,
        // with the line height's leading split evenly around it.
        let [line_span_ascent, line_span_descent] = crate::mounted::line_span(
            shaped_line.ascent,
            shaped_line.descent,
            shaped_line.line_height,
            self.state.view().device_ratio(),
        );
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
                }) => (*node, owners.as_slice(), *pseudo, Some(text.source())),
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
                        raw_owners,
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
            let (at, line_rtl) = match self.bidi {
                Some(bidi) => {
                    let at = bidi.text_offset(node, pseudo, glyph.source_start);
                    glyph.bidi_level = bidi.level(at);
                    (at, bidi.paragraph_rtl(at))
                }
                None => (0, line_rtl),
            };
            self.glyphs.push(PlacedGlyph {
                node,
                owners: raw_owners
                    .iter()
                    .copied()
                    .map(BoxKey::Element)
                    .chain(pseudo.map(|slot| BoxKey::Generated { owner: node, slot }))
                    .collect(),
                at,
                visual: None,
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
        // With the levels resolved over the whole context, each item's text
        // is cut where its level changes and every piece shaped at its own.
        let texts: Vec<Vec<(Cow<'_, PreparedText>, Option<u8>)>> = items
            .iter()
            .map(|item| match item {
                InlineItem::Text { text, .. } if text.is_empty() => Vec::new(),
                InlineItem::Text { node, pseudo, text, .. } => match self.bidi {
                    Some(bidi) => bidi
                        .level_runs(*node, *pseudo, text)
                        .into_iter()
                        .map(|(text, level)| (Cow::Owned(text), Some(level)))
                        .collect(),
                    None => vec![(Cow::Borrowed(text), None)],
                },
                InlineItem::Wbr { .. } | InlineItem::Break { .. } | InlineItem::Box { .. } => Vec::new(),
            })
            .collect();
        let mut spans: Vec<RichSpan<'_>> = Vec::new();
        for (item_idx, item) in items.iter().enumerate() {
            match item {
                InlineItem::Text { node, pseudo, .. } => {
                    let style = item_style(self.state, *node, *pseudo);
                    let font_size = style.font_size * self.scale;
                    for (text, level) in &texts[item_idx] {
                        spans.push(RichSpan {
                            span: ShapingSpan {
                                text,
                                family: Some(style.font_family.as_str()),
                                font_size,
                                line_height: self.state.view().line_height(style, font_size),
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
                            bidi_level: *level,
                        });
                    }
                }
                InlineItem::Wbr { node, .. } => {
                    let style = self.state.style(*node);
                    let font_size = style.font_size * self.scale;
                    // The break opportunity has no direction of its own, so
                    // it stays in the run before it.
                    let bidi_level = self
                        .bidi
                        .map(|_| spans.last().and_then(|span| span.bidi_level).unwrap_or(0));
                    spans.push(RichSpan {
                        span: ShapingSpan {
                            text: &wbr_text,
                            family: None,
                            font_size,
                            line_height: self.state.view().line_height(style, font_size),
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
                        bidi_level,
                    });
                }
                InlineItem::Break { .. } | InlineItem::Box { .. } => {}
            }
        }
        let root_style = self.state.style(self.root);
        let root_size = root_style.font_size * self.scale;
        let mut shaper = TextShaper::new(
            font_system,
            root_size,
            self.state.view().line_height(root_style, root_size),
        );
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
                direction: match self.bidi {
                    Some(bidi) => paragraph_direction(bidi, items),
                    None => super::super::layout::text_direction(root_style),
                },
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
        self.current_line().avail + self.slack
    }

    pub(super) fn remaining_width(&self) -> f32 {
        let cur = self.current_line();
        (cur.avail + self.slack - cur.rtl_indent - cur.width).max(0.0)
    }

    pub(super) fn current_line(&self) -> &LineBox {
        self.lines.last().expect("formatter always owns one line")
    }

    pub(super) fn current_line_mut(&mut self) -> &mut LineBox {
        self.lines.last_mut().expect("formatter always owns one line")
    }
}

/// The direction of the paragraph the text of `items` opens in, which is
/// what its pieces are shaped and cut short under. Each run in them is laid
/// out at the level it resolved to; the lines order the runs themselves.
fn paragraph_direction(bidi: &BidiText, items: &[InlineItem]) -> Direction {
    let at = items.iter().find_map(|item| match item {
        InlineItem::Text { node, pseudo, text, .. } => Some(bidi.text_offset(*node, *pseudo, text.source_offset(0))),
        _ => None,
    });
    if at.is_some_and(|at| bidi.paragraph_rtl(at)) {
        Direction::Rtl
    } else {
        Direction::Ltr
    }
}

pub(super) fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}
