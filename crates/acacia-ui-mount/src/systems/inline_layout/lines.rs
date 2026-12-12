use acacia_core::Rect;
use acacia_ui_style::{Display, PseudoElement, TextAlign, VerticalAlign};
use acacia_ui_text::{FontSystem, ShapedGlyph, ShapedLine, ShapedText, decoration};
use std::collections::HashMap;

use crate::mounted::MountedUiInstance;
use crate::systems::geometry::stacking::BoxKey;

use super::edges::{BoxMetrics, box_style, chain_relative_offset};
use super::format::FormattedContext;
use super::geometry::{expand_inline_edges, extend_bound, union_rects};

pub(super) struct PlacedGlyph {
    pub(super) node: u32,
    /// Every inline box the glyph is in, including any that does not
    /// form a box of its own (`display: contents`).
    pub(super) owners: Vec<BoxKey>,
    pub(super) line: usize,
    pub(super) source_line: usize,
    pub(super) line_rtl: bool,
    pub(super) baseline: f32,
    pub(super) y_offset_from_baseline: f32,
    pub(super) span_ascent: f32,
    pub(super) span_descent: f32,
    /// How far the content area of the glyph's font reaches above and
    /// below its baseline (CSS 2.1 §10.6.1).
    pub(super) content_ascent: f32,
    pub(super) content_descent: f32,
    pub(super) vertical_align: VerticalAlign,
    pub(super) delta_y: Option<f32>,
    pub(super) is_word_separator: bool,
    pub(super) underline_offset: Option<f32>,
    pub(super) glyph: ShapedGlyph,
}

pub(super) struct PlacedBox {
    pub(super) node: u32,
    pub(super) owners: Vec<BoxKey>,
    pub(super) line: usize,
    pub(super) rect: Rect,
    pub(super) metrics: BoxMetrics,
    pub(super) vertical_align: VerticalAlign,
    pub(super) top_rel: Option<f32>,
}

struct NodeShapeLine {
    baseline: f32,
    source_line: usize,
    rtl: bool,
    glyphs: Vec<(ShapedGlyph, Option<f32>)>,
}

#[derive(Clone, Copy)]
pub(super) struct LineBox {
    pub(super) y: f32,
    /// Where the line starts in the content box: past the floats beside it.
    pub(super) start: f32,
    /// The width the line is broken at: the content box's, less the floats
    /// beside it.
    pub(super) avail: f32,
    pub(super) width: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) height: f32,
    pub(super) min_height: f32,
    pub(super) baseline: Option<f32>,
    pub(super) has_content: bool,
    pub(super) forced_break: bool,
    pub(super) rtl_indent: f32,
}

impl LineBox {
    pub(super) fn empty(avail: f32) -> Self {
        Self {
            y: 0.0,
            start: 0.0,
            avail,
            width: 0.0,
            ascent: 0.0,
            descent: 0.0,
            height: 0.0,
            min_height: 0.0,
            baseline: None,
            has_content: false,
            forced_break: false,
            rtl_indent: 0.0,
        }
    }
}

pub(super) struct LineResolver<'a> {
    pub(super) state: &'a MountedUiInstance,
    pub(super) root: u32,
    pub(super) width: f32,
    pub(super) container_height: f32,
    pub(super) default_line_height: f32,
    pub(super) scale: f32,
    pub(super) lines: Vec<LineBox>,
    pub(super) glyphs: Vec<PlacedGlyph>,
    pub(super) boxes: Vec<PlacedBox>,
    pub(super) applied_edges: HashMap<(BoxKey, usize), (f32, f32)>,
    pub(super) empty_fragments: Vec<(BoxKey, usize, Rect)>,
}

impl LineResolver<'_> {
    pub(super) fn finish(mut self, font_system: &mut FontSystem) -> FormattedContext {
        self.resolve_vertical_positions();
        self.apply_line_alignment();
        self.build_result(font_system)
    }

    fn resolve_vertical_positions(&mut self) {
        // Every line box starts with the root inline box's strut: a
        // zero-width box in the root's font and line height (CSS 2.1
        // §10.8.1).
        let [strut_ascent, strut_descent] = super::edges::font_box(self.state, self.state.style(self.root), self.scale)
            .half_leading_split(self.default_line_height);
        let mut cursor_y = 0.0f32;
        for (line_index, line) in self.lines.iter_mut().enumerate() {
            line.y = cursor_y;
            if !line.has_content && line.min_height <= 0.0 {
                line.ascent = 0.0;
                line.descent = 0.0;
                line.height = 0.0;
                line.baseline = None;
                continue;
            }
            let (mut max_ascent, mut max_descent) = (strut_ascent, strut_descent);
            let mut max_line_rel_height = line.min_height;

            for glyph in self.glyphs.iter().filter(|g| g.line == line_index) {
                match glyph.delta_y {
                    Some(delta) => {
                        max_ascent = max_ascent.max((glyph.span_ascent - delta).max(0.0));
                        max_descent = max_descent.max((glyph.span_descent + delta).max(0.0));
                    }
                    None => {
                        max_line_rel_height = max_line_rel_height.max(glyph.span_ascent + glyph.span_descent);
                    }
                }
            }
            for placed in self.boxes.iter().filter(|b| b.line == line_index) {
                match placed.top_rel {
                    Some(top) => {
                        max_ascent = max_ascent.max((-top).max(0.0));
                        max_descent = max_descent.max((top + placed.metrics.outer_height).max(0.0));
                    }
                    None => {
                        max_line_rel_height = max_line_rel_height.max(placed.metrics.outer_height);
                    }
                }
            }

            let height = (max_ascent + max_descent).max(max_line_rel_height);
            max_descent = (height - max_ascent).max(max_descent);
            line.ascent = max_ascent;
            line.descent = max_descent;
            line.height = height;
            line.baseline = Some(max_ascent);
            cursor_y += height;

            let line_baseline = line.y + line.ascent;
            for glyph in self.glyphs.iter_mut().filter(|g| g.line == line_index) {
                let baseline = match (glyph.vertical_align, glyph.delta_y) {
                    (_, Some(delta)) => line_baseline + delta,
                    (VerticalAlign::Top, None) => line.y + glyph.span_ascent,
                    (VerticalAlign::Bottom, None) => line.y + line.height - glyph.span_descent,
                    _ => line_baseline,
                };
                glyph.baseline = baseline;
                glyph.glyph.y = baseline + glyph.y_offset_from_baseline;
            }
            for placed in self.boxes.iter_mut().filter(|b| b.line == line_index) {
                let outer_top = match (placed.vertical_align, placed.top_rel) {
                    (_, Some(top)) => line_baseline + top,
                    (VerticalAlign::Top, None) => line.y,
                    (VerticalAlign::Bottom, None) => line.y + line.height - placed.metrics.outer_height,
                    _ => line_baseline - placed.metrics.baseline_offset,
                };
                placed.rect.y = outer_top + placed.metrics.margin_top;
            }
        }
    }

    fn apply_line_alignment(&mut self) {
        let align = self.state.style(self.root).text_align;
        let line_count = self.lines.len();
        for line_index in 0..line_count {
            let line = self.lines[line_index];
            let avail = if line.avail.is_finite() {
                (line.avail - line.rtl_indent).max(0.0)
            } else {
                f32::INFINITY
            };
            if align == TextAlign::Justify && avail.is_finite() && line_index + 1 < line_count && !line.forced_break {
                justify_inline_line(
                    &mut self.glyphs,
                    &mut self.boxes,
                    &mut self.empty_fragments,
                    line_index,
                    avail,
                );
            }
            let remaining = if avail.is_finite() {
                (avail - line.width).max(0.0)
            } else {
                0.0
            };
            let offset = line.start
                + match align {
                    TextAlign::Center => remaining * 0.5,
                    TextAlign::Right => remaining,
                    TextAlign::Left | TextAlign::Justify => 0.0,
                };
            for glyph in self.glyphs.iter_mut().filter(|glyph| glyph.line == line_index) {
                glyph.glyph.layout_x += offset;
                glyph.glyph.x += offset;
            }
            for placed in self.boxes.iter_mut().filter(|placed| placed.line == line_index) {
                placed.rect.x += offset;
            }
            for (_, empty_line, rect) in self.empty_fragments.iter_mut().filter(|(_, l, _)| *l == line_index) {
                let _ = empty_line;
                rect.x += offset;
                rect.y = line.y;
                rect.height = line.height;
            }
        }
    }

    fn build_result(self, font_system: &mut FontSystem) -> FormattedContext {
        let mut bounds: HashMap<(BoxKey, usize), Rect> = HashMap::new();
        for glyph in &self.glyphs {
            // An inline box's content area is its font's, around its
            // baseline, whatever the height of the line (CSS 2.1 §10.6.1).
            let rect = Rect {
                x: glyph.glyph.layout_x,
                y: glyph.baseline - glyph.content_ascent,
                width: glyph.glyph.advance_width,
                height: glyph.content_ascent + glyph.content_descent,
            };
            extend_bound(&mut bounds, (BoxKey::Element(glyph.node), glyph.line), rect);
            for &owner in &glyph.owners {
                extend_bound(&mut bounds, (owner, glyph.line), rect);
            }
        }
        for placed in &self.boxes {
            extend_bound(&mut bounds, (BoxKey::Element(placed.node), placed.line), placed.rect);
            for &owner in &placed.owners {
                extend_bound(&mut bounds, (owner, placed.line), placed.rect);
            }
        }
        for (owner, line, rect) in &self.empty_fragments {
            extend_bound(&mut bounds, (*owner, *line), *rect);
        }

        let basis_w = if self.width.is_finite() { self.width } else { 0.0 };
        let basis_h = self.container_height;
        let mut fragments: HashMap<u32, Vec<(usize, Rect)>> = HashMap::new();
        let mut generated_fragments: HashMap<(u32, PseudoElement), Vec<(usize, Rect)>> = HashMap::new();
        for ((key, line), mut rect) in bounds {
            let style = box_style(self.state, key);
            if style.display == Display::Contents {
                continue;
            }
            let (node, inline_box) = match key {
                BoxKey::Element(node) => (
                    node,
                    node != self.root
                        && self.state.dom().node(node).is_element()
                        && style.display == Display::Inline
                        && !super::is_replaced_or_control(self.state.view(), node),
                ),
                BoxKey::Generated { owner, .. } => (owner, true),
            };
            if inline_box {
                let (left_bp, right_bp) = self.applied_edges.get(&(key, line)).copied().unwrap_or((0.0, 0.0));
                rect = expand_inline_edges(rect, style, self.width, left_bp, right_bp);
            }
            let rel = chain_relative_offset(self.state, self.root, node, basis_w, basis_h);
            rect.x += rel[0];
            rect.y += rel[1];
            match key {
                BoxKey::Element(node) => fragments.entry(node).or_default().push((line, rect)),
                BoxKey::Generated { owner, slot } => {
                    generated_fragments.entry((owner, slot)).or_default().push((line, rect));
                }
            }
        }

        let mut node_boxes = HashMap::new();
        let fragments = fragments
            .into_iter()
            .map(|(node, mut entries)| {
                entries.sort_by_key(|(line, _)| *line);
                let rects: Vec<Rect> = entries.into_iter().map(|(_, rect)| rect).collect();
                if let Some(union) = union_rects(&rects) {
                    node_boxes.insert(node, union);
                }
                (node, rects)
            })
            .collect();

        let generated_fragments = generated_fragments
            .into_iter()
            .map(|(key, mut entries)| {
                entries.sort_by_key(|(line, _)| *line);
                (key, entries.into_iter().map(|(_, rect)| rect).collect())
            })
            .collect();

        let mut shape_lines: HashMap<(u32, usize), NodeShapeLine> = HashMap::new();
        for mut placed in self.glyphs {
            let rel = chain_relative_offset(self.state, self.root, placed.node, basis_w, basis_h);
            placed.baseline += rel[1];
            placed.glyph.layout_x += rel[0];
            placed.glyph.x += rel[0];
            placed.glyph.y += rel[1];
            let entry = shape_lines
                .entry((placed.node, placed.line))
                .or_insert_with(|| NodeShapeLine {
                    baseline: placed.baseline,
                    source_line: placed.source_line,
                    rtl: placed.line_rtl,
                    glyphs: Vec::new(),
                });
            entry.glyphs.push((placed.glyph, placed.underline_offset));
        }
        let mut per_node: HashMap<u32, Vec<(usize, ShapedLine)>> = HashMap::new();
        for ((node, line), mut shape_line) in shape_lines {
            shape_line.glyphs.sort_by(|left, right| left.0.x.total_cmp(&right.0.x));
            let line_box = self.lines[line];
            let offsets: Vec<Option<f32>> = shape_line.glyphs.iter().map(|(_, off)| *off).collect();
            let glyphs: Vec<ShapedGlyph> = shape_line.glyphs.into_iter().map(|(g, _)| g).collect();
            let decorations =
                decoration::line_runs_with_offsets(&glyphs, shape_line.baseline, font_system, |idx, _| offsets[idx]);
            per_node.entry(node).or_default().push((
                line,
                ShapedLine {
                    decorations,
                    glyphs,
                    source_line: shape_line.source_line,
                    rtl: shape_line.rtl,
                    top: line_box.y,
                    y: shape_line.baseline,
                    line_height: line_box.height,
                },
            ));
        }
        let shapes = per_node
            .into_iter()
            .map(|(node, mut lines)| {
                lines.sort_by_key(|(line, _)| *line);
                let lines: Vec<ShapedLine> = lines.into_iter().map(|(_, line)| line).collect();
                let width = lines
                    .iter()
                    .map(super::format::shaped_line_width)
                    .fold(0.0f32, f32::max);
                let height = lines.last().map_or(0.0, |line| line.top + line.line_height);
                (
                    node,
                    ShapedText {
                        lines,
                        width,
                        height,
                        stroke_width: 0.0,
                        sdf: false,
                        ranges: Vec::new(),
                    },
                )
            })
            .collect();

        let intrinsic_width = self
            .lines
            .iter()
            .map(|line| line.start + line.width)
            .fold(0.0, f32::max);
        let intrinsic_height = self.lines.iter().map(|line| line.y + line.height).fold(0.0, f32::max);
        let first_baseline = self.lines.iter().find_map(|line| line.baseline.map(|b| line.y + b));
        let last_baseline = self
            .lines
            .iter()
            .rev()
            .find_map(|line| line.baseline.map(|b| line.y + b));
        FormattedContext {
            intrinsic_size: [intrinsic_width, intrinsic_height],
            first_baseline,
            last_baseline,
            node_boxes,
            fragments,
            shapes,
            generated_fragments,
        }
    }
}

fn justify_inline_line(
    glyphs: &mut [PlacedGlyph],
    boxes: &mut [PlacedBox],
    empty_fragments: &mut [(BoxKey, usize, Rect)],
    line_index: usize,
    target_width: f32,
) {
    #[derive(Clone, Copy)]
    enum Entry {
        Glyph(usize, f32, f32, bool, Option<(usize, usize)>, u32),
        Box(usize, f32, f32),
        Empty(usize, f32),
    }
    impl Entry {
        fn x(&self) -> f32 {
            match *self {
                Self::Glyph(_, x, _, _, _, _) | Self::Box(_, x, _) | Self::Empty(_, x) => x,
            }
        }
    }

    let mut entries = Vec::new();
    for (idx, g) in glyphs.iter().enumerate() {
        if g.line == line_index {
            let x = g.glyph.layout_x;
            entries.push(Entry::Glyph(
                idx,
                x,
                x + g.glyph.advance_width,
                g.is_word_separator,
                Some((g.glyph.source_start, g.glyph.source_end)),
                g.node,
            ));
        }
    }
    for (idx, b) in boxes.iter().enumerate() {
        if b.line == line_index {
            entries.push(Entry::Box(idx, b.rect.x, b.rect.x + b.rect.width));
        }
    }
    for (idx, (_, l, rect)) in empty_fragments.iter().enumerate() {
        if *l == line_index {
            entries.push(Entry::Empty(idx, rect.x));
        }
    }
    entries.sort_by(|a, b| a.x().total_cmp(&b.x()));
    let is_word_content = |e: &Entry| matches!(e, Entry::Glyph(_, _, _, false, _, _) | Entry::Box(_, _, _));
    let Some(first) = entries.iter().position(is_word_content) else {
        return;
    };
    let Some(last) = entries.iter().rposition(is_word_content) else {
        return;
    };
    if first >= last {
        return;
    }
    let last_right = match entries[last] {
        Entry::Glyph(_, _, end, _, _, _) | Entry::Box(_, _, end) => end,
        Entry::Empty(_, x) => x,
    };
    let slack = (target_width - last_right).max(0.0);
    if slack <= 0.5 {
        return;
    }
    let mut gap_indices = Vec::new();
    let mut prev_cluster: Option<(u32, Option<(usize, usize)>)> = None;
    for (pos, entry) in entries.iter().enumerate().take(last).skip(first + 1) {
        if let Entry::Glyph(_, _, _, true, range, node) = *entry {
            let key = (node, range);
            if prev_cluster != Some(key) {
                gap_indices.push(pos);
                prev_cluster = Some(key);
            }
        } else {
            prev_cluster = None;
        }
    }
    if gap_indices.is_empty() {
        return;
    }
    let delta = slack / gap_indices.len() as f32;
    let is_gap: Vec<bool> = (0..entries.len()).map(|pos| gap_indices.contains(&pos)).collect();
    let mut shift = 0.0f32;
    for (pos, entry) in entries.iter().enumerate() {
        match *entry {
            Entry::Glyph(idx, _, _, _, _, _) => {
                glyphs[idx].glyph.layout_x += shift;
                glyphs[idx].glyph.x += shift;
                if is_gap[pos] {
                    glyphs[idx].glyph.advance_width += delta;
                    shift += delta;
                }
            }
            Entry::Box(idx, _, _) => boxes[idx].rect.x += shift,
            Entry::Empty(idx, _) => empty_fragments[idx].2.x += shift,
        }
    }
}
