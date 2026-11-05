//! Edit geometry: a point resolved to a caret in the source text, and a caret
//! or a selected source range resolved back to the rectangles that paint them.
//!
//! Shaping reorders and wraps text, so neither direction is a straight mapping.
//! One logical range can occupy several visual runs of one line, and one byte
//! offset can name two visual places when a soft wrap falls on it. Everything
//! here answers in the shape's own coordinates; the caller adds the box origin
//! and whatever alignment offset it painted the shape with.

use std::ops::Range;

use crate::shaped_text::{ShapedLine, ShapedText, cluster_edge_x, cluster_edges};

/// Which side of a soft-wrap boundary a caret at that boundary belongs to.
///
/// The two sides are one byte offset and two visual places: the end of the line
/// that broke, and the start of the line that continues it. Only a caret placed
/// at such a boundary is ambiguous, so everything else is `Downstream`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAffinity {
    /// The start of the line that follows the break.
    #[default]
    Downstream,
    /// The end of the line that broke.
    Upstream,
}

/// A point resolved against a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextHit {
    /// UTF-8 byte offset in the source text the shape was prepared from.
    pub offset: usize,
    /// Which visual place that offset was hit at.
    pub affinity: TextAffinity,
}

/// A caret's rectangle in shape coordinates. Its width is the caller's: a caret
/// is a painting decision, the line box it stands in is not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaretRect {
    pub x: f32,
    pub top: f32,
    pub height: f32,
}

/// One visual run of a selected source range, in shape coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionRect {
    pub x: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// Distance under which two runs on one line are one rectangle. Adjacent
/// clusters meet exactly, but their edges are computed independently and can
/// disagree in the last bit of a float.
const RUN_EPSILON: f32 = 0.01;

impl ShapedLine {
    /// The source bytes this visual line covers, or `None` for a line that
    /// shaped no glyphs. Bidi reorders the glyphs, so the span is the extent of
    /// their clusters rather than the first and last one's.
    pub fn source_span(&self) -> Option<Range<usize>> {
        let mut span: Option<Range<usize>> = None;
        for glyph in &self.glyphs {
            span = Some(match span {
                Some(current) => {
                    current.start.min(glyph.source_start)..current.end.max(glyph.source_end)
                }
                None => glyph.source_start..glyph.source_end,
            });
        }
        span
    }

    /// The source offset whose cluster edge sits nearest `x` on this line.
    ///
    /// Every edge is a candidate, including the ones inside a cluster that
    /// stands for several source graphemes, so a click into a ligature or a
    /// collapsed white-space run lands where it looks like it landed.
    pub fn offset_at_x(&self, source: &str, x: f32) -> usize {
        let mut nearest: Option<(f32, usize)> = None;
        for glyph in &self.glyphs {
            for offset in cluster_edges(glyph, source) {
                let distance = (cluster_edge_x(glyph, source, offset) - x).abs();
                if nearest.is_none_or(|(best, _)| distance < best) {
                    nearest = Some((distance, offset));
                }
            }
        }
        match nearest {
            Some((_, offset)) => offset,
            None => self.source_span().map_or(0, |span| span.start),
        }
    }
}

impl ShapedText {
    /// Resolve a point in shape coordinates to the caret it names.
    ///
    /// A point above or below the shape clamps to its first or last line, and a
    /// point past the end of a line clamps to that line's nearest edge, so a
    /// drag that leaves the text keeps selecting rather than jumping.
    pub fn hit_test(&self, source: &str, point: [f32; 2]) -> TextHit {
        let Some(index) = self.line_at_y(point[1]) else {
            return TextHit {
                offset: 0,
                affinity: TextAffinity::Downstream,
            };
        };
        let offset = self.lines[index].offset_at_x(source, point[0]);
        TextHit {
            offset,
            affinity: self.affinity_at(index, offset),
        }
    }

    /// The line box a caret at `offset` stands in, or `None` when the shape has
    /// no line that shaped anything.
    pub fn caret_rect(
        &self,
        source: &str,
        offset: usize,
        affinity: TextAffinity,
    ) -> Option<CaretRect> {
        let line = &self.lines[self.caret_line(offset, affinity)?];
        Some(CaretRect {
            x: line.caret_offset_x(source, offset),
            top: line.top,
            height: line.line_height,
        })
    }

    /// The rectangles covering `range` of the source text.
    ///
    /// One per visual run: a range that wraps produces one rectangle per line,
    /// and a range that crosses a direction change produces one per visual run
    /// of the line it changes on. Runs that meet are merged, so continuous text
    /// paints as one rectangle rather than one per cluster.
    pub fn selection_rects(&self, source: &str, range: Range<usize>) -> Vec<SelectionRect> {
        let mut rects = Vec::new();
        if range.start >= range.end {
            return rects;
        }
        for line in &self.lines {
            let mut runs: Vec<(f32, f32)> = Vec::new();
            for glyph in &line.glyphs {
                let start = glyph.source_start.max(range.start);
                let end = glyph.source_end.min(range.end);
                if start >= end {
                    continue;
                }
                let near = cluster_edge_x(glyph, source, start);
                let far = cluster_edge_x(glyph, source, end);
                runs.push((near.min(far), near.max(far)));
            }
            runs.sort_by(|left, right| left.0.total_cmp(&right.0));
            let mut merged: Option<(f32, f32)> = None;
            for (start, end) in runs {
                merged = Some(match merged {
                    Some((open, close)) if start <= close + RUN_EPSILON => (open, close.max(end)),
                    Some(previous) => {
                        push_selection_rect(&mut rects, line, previous);
                        (start, end)
                    }
                    None => (start, end),
                });
            }
            if let Some(run) = merged {
                push_selection_rect(&mut rects, line, run);
            }
        }
        rects
    }

    /// The visual line `y` falls on, clamped to the shape's first and last.
    fn line_at_y(&self, y: f32) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let hit = self
            .lines
            .iter()
            .position(|line| y < line.top + line.line_height);
        Some(hit.unwrap_or(self.lines.len() - 1))
    }

    /// A caret at the end of a soft-wrapped line belongs to that line: a click
    /// past the end of the first line stays where it was clicked instead of
    /// jumping to the start of the second. A hard line break is two offsets and
    /// needs no such choice.
    fn affinity_at(&self, line: usize, offset: usize) -> TextAffinity {
        let Some(span) = self.lines[line].source_span() else {
            return TextAffinity::Downstream;
        };
        if offset != span.end {
            return TextAffinity::Downstream;
        }
        match self.lines.get(line + 1) {
            Some(next)
                if next.source_line == self.lines[line].source_line
                    && next.source_span().is_some_and(|span| span.start == offset) =>
            {
                TextAffinity::Upstream
            }
            _ => TextAffinity::Downstream,
        }
    }

    /// The line index a caret at `offset` paints on. Both lines of a soft wrap
    /// cover the offset it broke at, and affinity picks between them; an offset
    /// no line covers falls back to the nearest one.
    fn caret_line(&self, offset: usize, affinity: TextAffinity) -> Option<usize> {
        let mut first = None;
        let mut last = None;
        for (index, line) in self.lines.iter().enumerate() {
            let Some(span) = line.source_span() else {
                continue;
            };
            if offset < span.start || offset > span.end {
                continue;
            }
            first.get_or_insert(index);
            last = Some(index);
        }
        let covering = match affinity {
            TextAffinity::Upstream => first,
            TextAffinity::Downstream => last,
        };
        covering.or_else(|| self.nearest_line(offset))
    }

    /// The line whose span is closest to `offset`, for an offset the shape does
    /// not cover -- text edited since it was shaped, or a shape cut short by an
    /// ellipsis.
    fn nearest_line(&self, offset: usize) -> Option<usize> {
        let mut nearest: Option<(usize, usize)> = None;
        for (index, line) in self.lines.iter().enumerate() {
            let Some(span) = line.source_span() else {
                continue;
            };
            let distance = if offset < span.start {
                span.start - offset
            } else {
                offset.saturating_sub(span.end)
            };
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, index));
            }
        }
        nearest.map(|(_, index)| index)
    }
}

fn push_selection_rect(rects: &mut Vec<SelectionRect>, line: &ShapedLine, run: (f32, f32)) {
    let width = run.1 - run.0;
    if width <= 0.0 {
        return;
    }
    rects.push(SelectionRect {
        x: run.0,
        top: line.top,
        width,
        height: line.line_height,
    });
}

#[cfg(test)]
#[path = "tests/edit/mod.rs"]
mod tests;
