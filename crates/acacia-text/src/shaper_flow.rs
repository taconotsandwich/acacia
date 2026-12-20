use crate::font_system::{FamilyCandidate, FontSystem};
use crate::shaped_text::ShapedLine;

/// Partition `text` into contiguous runs backed by the first family in `chain`
/// that contains a glyph for each non-whitespace cluster.
pub(crate) fn split_family_runs<'s, 'a>(
    font_system: &mut FontSystem,
    text: &'s str,
    chain: &'a [FamilyCandidate],
    weight: u16,
) -> Vec<(&'s str, Option<&'a str>)> {
    if chain.is_empty() {
        return vec![(text, None)];
    }
    if chain.len() == 1 || text.is_empty() {
        return vec![(text, Some(chain[0].family.as_str()))];
    }
    let mut out = Vec::new();
    let mut current = 0usize;
    let mut start = 0usize;
    for (offset, ch) in text.char_indices() {
        if ch.is_control() || ch.is_whitespace() {
            continue;
        }
        let chosen = (0..chain.len())
            .find(|&idx| font_system.candidate_covers_char(&chain[idx], ch, weight))
            .unwrap_or(0);
        if chosen != current && offset > start {
            out.push((&text[start..offset], Some(chain[current].family.as_str())));
            start = offset;
        }
        current = chosen;
    }
    if start < text.len() || out.is_empty() {
        out.push((&text[start..], Some(chain[current].family.as_str())));
    }
    out
}

/// Apply CSS `text-indent` shift to line 0 glyphs and return updated line width.
pub(crate) fn apply_first_line_indent(line: &mut ShapedLine, line_width: f32, indent: f32) -> f32 {
    if indent == 0.0 || line.rtl {
        return line_width;
    }
    for glyph in &mut line.glyphs {
        glyph.layout_x += indent;
        glyph.x += indent;
    }
    (line_width + indent).max(0.0)
}

/// Distribute horizontal `slack` across internal inter-word separator glyphs.
pub(crate) fn justify_shaped_line(
    line: &mut ShapedLine,
    target_width: f32,
    is_space: impl Fn(usize) -> bool,
) -> Option<f32> {
    if !target_width.is_finite() || line.glyphs.len() < 2 {
        return None;
    }
    let mut vis: Vec<usize> = (0..line.glyphs.len()).collect();
    vis.sort_by(|&a, &b| line.glyphs[a].layout_x.total_cmp(&line.glyphs[b].layout_x));
    let first = vis.iter().position(|&idx| !is_space(idx))?;
    let last = vis.iter().rposition(|&idx| !is_space(idx))?;
    if first >= last {
        return None;
    }
    let span_left = line.glyphs[vis[first]].layout_x;
    let last_g = &line.glyphs[vis[last]];
    let span_right = last_g.layout_x + last_g.advance_width;
    let slack = if line.rtl {
        span_left.max(0.0)
    } else {
        (target_width - span_right).max(0.0)
    };
    if slack <= 0.5 {
        return None;
    }
    let mut gaps = Vec::new();
    let mut prev_range: Option<(usize, usize)> = None;
    for &idx in &vis[(first + 1)..last] {
        let g = &line.glyphs[idx];
        if is_space(idx) && prev_range != Some((g.source_start, g.source_end)) {
            gaps.push(idx);
            prev_range = Some((g.source_start, g.source_end));
        } else {
            prev_range = None;
        }
    }
    if gaps.is_empty() {
        return None;
    }
    let delta = slack / gaps.len() as f32;
    let gap_set: Vec<bool> = vis.iter().map(|idx| gaps.contains(idx)).collect();
    let mut shift = if line.rtl { -slack } else { 0.0 };
    for (vis_pos, &glyph_idx) in vis.iter().enumerate() {
        let g = &mut line.glyphs[glyph_idx];
        g.layout_x += shift;
        g.x += shift;
        if gap_set[vis_pos] {
            g.advance_width += delta;
            shift += delta;
        }
    }
    Some(span_right.max(target_width))
}
