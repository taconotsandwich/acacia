use acacia_core::Rect;
use acacia_ui_style::{Display, TextAlign, VerticalAlign};
use acacia_ui_text::{FontSystem, ShapedGlyph, ShapedLine, ShapedText, decoration};
use std::collections::HashMap;

use crate::mounted::MountedUiInstance;

use super::collect::definite_content_height;
use super::edges::{BoxMetrics, chain_relative_offset};
use super::format::FormattedContext;
use super::geometry::{expand_inline_edges, extend_bound, union_rects};

pub(super) struct PlacedGlyph {
    pub(super) node: u32,
    pub(super) owners: Vec<u32>,
    pub(super) line: usize,
    pub(super) source_line: usize,
    pub(super) line_rtl: bool,
    pub(super) baseline: f32,
    pub(super) y_offset_from_baseline: f32,
    pub(super) span_ascent: f32,
    pub(super) span_descent: f32,
    pub(super) vertical_align: VerticalAlign,
    pub(super) delta_y: Option<f32>,
    pub(super) glyph: ShapedGlyph,
}

pub(super) struct PlacedBox {
    pub(super) node: u32,
    pub(super) owners: Vec<u32>,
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
    glyphs: Vec<ShapedGlyph>,
}

#[derive(Clone, Copy)]
pub(super) struct LineBox {
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) height: f32,
    pub(super) min_height: f32,
    pub(super) baseline: Option<f32>,
    pub(super) has_content: bool,
}

impl LineBox {
    pub(super) fn empty() -> Self {
        Self {
            y: 0.0,
            width: 0.0,
            ascent: 0.0,
            descent: 0.0,
            height: 0.0,
            min_height: 0.0,
            baseline: None,
            has_content: false,
        }
    }
}

pub(super) struct LineResolver<'a> {
    pub(super) state: &'a MountedUiInstance,
    pub(super) root: u32,
    pub(super) width: f32,
    pub(super) default_line_height: f32,
    pub(super) scale: f32,
    pub(super) lines: Vec<LineBox>,
    pub(super) glyphs: Vec<PlacedGlyph>,
    pub(super) boxes: Vec<PlacedBox>,
    pub(super) applied_edges: HashMap<(u32, usize), (f32, f32)>,
    pub(super) empty_fragments: Vec<(u32, usize, Rect)>,
}

impl LineResolver<'_> {
    pub(super) fn finish(mut self, font_system: &mut FontSystem) -> FormattedContext {
        self.resolve_vertical_positions();
        self.apply_line_alignment();
        self.build_result(font_system)
    }

    fn resolve_vertical_positions(&mut self) {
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
            let (mut max_ascent, mut max_descent) = (0.0f32, 0.0f32);
            let mut max_line_rel_height = 0.0f32;
            let mut has_baseline_item = false;

            for glyph in self.glyphs.iter().filter(|g| g.line == line_index) {
                match glyph.delta_y {
                    Some(delta) => {
                        has_baseline_item = true;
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
                        has_baseline_item = true;
                        max_ascent = max_ascent.max((-top).max(0.0));
                        max_descent = max_descent.max((top + placed.metrics.outer_height).max(0.0));
                    }
                    None => {
                        max_line_rel_height = max_line_rel_height.max(placed.metrics.outer_height);
                    }
                }
            }

            let target_min = line.min_height.max(if line.has_content {
                self.default_line_height
            } else {
                0.0
            });
            if !has_baseline_item {
                max_ascent = 0.8 * (self.state.style(self.root).font_size * self.scale);
                max_descent = (target_min - max_ascent).max(0.0);
            } else if max_ascent + max_descent < target_min {
                let extra = (target_min - (max_ascent + max_descent)) * 0.5;
                max_ascent += extra;
                max_descent += extra;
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
        for (line_index, line) in self.lines.iter().enumerate() {
            let remaining = if self.width.is_finite() {
                (self.width - line.width).max(0.0)
            } else {
                0.0
            };
            let offset = match align {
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
        let mut bounds: HashMap<(u32, usize), Rect> = HashMap::new();
        for glyph in &self.glyphs {
            let line = self.lines[glyph.line];
            let shifted = glyph.delta_y.is_none_or(|d| d.abs() > f32::EPSILON);
            let (rect_y, rect_h) = if shifted {
                (
                    glyph.baseline - glyph.span_ascent,
                    glyph.span_ascent + glyph.span_descent,
                )
            } else {
                (line.y, line.height)
            };
            let rect = Rect {
                x: glyph.glyph.layout_x,
                y: rect_y,
                width: glyph.glyph.advance_width,
                height: rect_h,
            };
            extend_bound(&mut bounds, (glyph.node, glyph.line), rect);
            for &owner in &glyph.owners {
                extend_bound(&mut bounds, (owner, glyph.line), rect);
            }
        }
        for placed in &self.boxes {
            extend_bound(&mut bounds, (placed.node, placed.line), placed.rect);
            for &owner in &placed.owners {
                extend_bound(&mut bounds, (owner, placed.line), placed.rect);
            }
        }
        for (owner, line, rect) in &self.empty_fragments {
            extend_bound(&mut bounds, (*owner, *line), *rect);
        }

        let basis_w = if self.width.is_finite() { self.width } else { 0.0 };
        let basis_h = definite_content_height(self.state, self.root, self.width);
        let mut fragments: HashMap<u32, Vec<(usize, Rect)>> = HashMap::new();
        for ((node, line), mut rect) in bounds {
            let style = self.state.style(node);
            if style.display == Display::Contents {
                continue;
            }
            if node != self.root
                && self.state.dom().node(node).is_element()
                && style.display == Display::Inline
                && !super::is_replaced_or_control(&self.state.dom().node(node).tag)
            {
                let (left_bp, right_bp) = self.applied_edges.get(&(node, line)).copied().unwrap_or((0.0, 0.0));
                rect = expand_inline_edges(rect, style, self.width, left_bp, right_bp);
            }
            let rel = chain_relative_offset(self.state, self.root, node, basis_w, basis_h);
            rect.x += rel[0];
            rect.y += rel[1];
            fragments.entry(node).or_default().push((line, rect));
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
            entry.glyphs.push(placed.glyph);
        }
        let mut per_node: HashMap<u32, Vec<(usize, ShapedLine)>> = HashMap::new();
        for ((node, line), mut shape_line) in shape_lines {
            shape_line.glyphs.sort_by(|left, right| left.x.total_cmp(&right.x));
            let line_box = self.lines[line];
            per_node.entry(node).or_default().push((
                line,
                ShapedLine {
                    decorations: decoration::line_runs(&shape_line.glyphs, shape_line.baseline, font_system),
                    glyphs: shape_line.glyphs,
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

        let intrinsic_width = self.lines.iter().map(|line| line.width).fold(0.0, f32::max);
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
        }
    }
}
