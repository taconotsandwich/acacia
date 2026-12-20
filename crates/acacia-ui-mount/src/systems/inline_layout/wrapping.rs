//! CSS Text 3 §5.1 common-ancestor soft-wrap rules and indivisible cluster
//! bounds across inline text runs and atomic inline boxes.

use std::collections::HashSet;

use acacia_ui_text::{
    FontSystem, InlineFragment, InlinePreparation, PreparedText, ShapedLine, ShapedText, prepare_inline_fragments,
};

use crate::mounted::MountedUIInstance;
use crate::systems::geometry::stacking::BoxKey;

use super::edges::{box_metrics, effective_owners, item_style};
use super::format::{Formatter, InlineItem, shaped_line_width};
use super::pieces::piece_end;

/// Deepest inline ancestor shared by `owners_a` and `owners_b`, falling back
/// to the IFC `root`.
pub(super) fn deepest_common_ancestor(owners_a: &[u32], owners_b: &[u32], root: u32) -> u32 {
    let mut lca = root;
    for (&a, &b) in owners_a.iter().zip(owners_b.iter()) {
        if a == b {
            lca = a;
        } else {
            break;
        }
    }
    lca
}

/// CSS Text 3 §5.1: whether a soft wrap opportunity is permitted at the
/// boundary between two adjacent inline items, governed by the `white-space`
/// property of their deepest common ancestor.
pub(super) fn can_wrap_between(state: &MountedUIInstance, root: u32, owners_a: &[u32], owners_b: &[u32]) -> bool {
    let lca = deepest_common_ancestor(owners_a, owners_b, root);
    state.style(lca).white_space.wraps()
}

pub(super) fn item_owners(item: &InlineItem) -> &[u32] {
    match item {
        InlineItem::Text { owners, .. }
        | InlineItem::Break { owners, .. }
        | InlineItem::Wbr { owners, .. }
        | InlineItem::Box { owners, .. } => owners,
    }
}

pub(super) fn item_wraps_internally(state: &MountedUIInstance, root: u32, item: &InlineItem) -> bool {
    match item {
        InlineItem::Box { .. } => false,
        InlineItem::Break { .. } => true,
        InlineItem::Wbr { owners, .. } => state.style(owners.last().copied().unwrap_or(root)).white_space.wraps(),
        InlineItem::Text { node, pseudo, .. } => item_style(state, *node, *pseudo).white_space.wraps(),
    }
}

pub(super) fn item_has_forced_break(state: &MountedUIInstance, item: &InlineItem) -> bool {
    match item {
        InlineItem::Break { .. } => true,
        InlineItem::Text { node, pseudo, text, .. } => {
            item_style(state, *node, *pseudo).white_space.preserves_breaks() && text.source().contains('\n')
        }
        InlineItem::Wbr { .. } | InlineItem::Box { .. } => false,
    }
}

/// End index (exclusive) of the indivisible cluster starting at `start`,
/// spanning adjacent boxes and non-wrapping text runs whose boundaries forbid
/// soft line breaks.
pub(super) fn find_glued_cluster_end(
    state: &MountedUIInstance,
    root: u32,
    items: &[InlineItem],
    start: usize,
) -> usize {
    let mut end = start + 1;
    while end < items.len() {
        if matches!(items[end], InlineItem::Break { .. }) || item_has_forced_break(state, &items[end - 1]) {
            break;
        }
        if can_wrap_between(state, root, item_owners(&items[end - 1]), item_owners(&items[end])) {
            break;
        }
        if item_wraps_internally(state, root, &items[end]) {
            break;
        }
        end += 1;
    }
    end
}

/// If the text group `items[start..text_end]` ends with a non-wrapping tail
/// that is glued to a following `InlineItem::Box` at `text_end`, return the
/// start index of that indivisible tail so the formatter can wrap it together
/// with the box as one cluster.
pub(super) fn find_glued_tail_start(
    state: &MountedUIInstance,
    root: u32,
    items: &[InlineItem],
    start: usize,
    text_end: usize,
) -> Option<usize> {
    if text_end <= start || !matches!(items.get(text_end), Some(InlineItem::Box { .. })) {
        return None;
    }
    if can_wrap_between(
        state,
        root,
        item_owners(&items[text_end - 1]),
        item_owners(&items[text_end]),
    ) {
        return None;
    }
    if item_wraps_internally(state, root, &items[text_end - 1]) || item_has_forced_break(state, &items[text_end - 1]) {
        return None;
    }
    let mut i = text_end - 1;
    while i > start {
        if item_has_forced_break(state, &items[i - 1])
            || item_wraps_internally(state, root, &items[i - 1])
            || can_wrap_between(state, root, item_owners(&items[i - 1]), item_owners(&items[i]))
        {
            break;
        }
        i -= 1;
    }
    Some(i)
}

pub(super) fn split_items_after_line(
    items: &[InlineItem],
    line: &ShapedLine,
) -> Option<(Vec<InlineItem>, Vec<InlineItem>)> {
    // The line ends at its last glyph in source order, which right to
    // left text lays out first.
    let last_glyph = line
        .glyphs
        .iter()
        .max_by_key(|glyph| (glyph.metadata, glyph.source_end))?;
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

pub(super) fn trim_leading_space(items: &mut Vec<InlineItem>) {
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

pub(super) fn prepare_text_items(state: &MountedUIInstance, items: &mut [InlineItem], options: InlinePreparation) {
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
                    language: style.language.as_deref(),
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

pub(super) fn wrapped(shape: &ShapedText) -> bool {
    shape
        .lines
        .windows(2)
        .any(|pair| pair[0].source_line == pair[1].source_line)
}

pub(super) fn prepared_of(item: &InlineItem) -> Option<&PreparedText> {
    match item {
        InlineItem::Text { text, .. } => Some(text),
        _ => None,
    }
}

pub(super) fn max_item_line_height(state: &MountedUIInstance, items: &[InlineItem], scale: f32) -> f32 {
    items
        .iter()
        .filter_map(|item| match item {
            InlineItem::Text { node, pseudo, .. } => {
                let style = item_style(state, *node, *pseudo);
                Some(state.view().line_height(style, style.font_size * scale))
            }
            _ => None,
        })
        .fold(0.0, f32::max)
}

pub(super) fn is_inline_word_separator(ch: char) -> bool {
    matches!(
        ch,
        '\u{0020}' | '\u{00a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{1091f}'
    )
}

impl Formatter<'_> {
    pub(super) fn place_glued_cluster(
        &mut self,
        items: &mut [InlineItem],
        start: usize,
        end: usize,
        allow_before: bool,
        font_system: &mut FontSystem,
    ) {
        if allow_before && self.current_line().has_content {
            let cluster_w = self.measure_cluster_width(&items[start..end], start, font_system);
            if cluster_w > self.remaining_width() {
                self.start_line();
            }
        }
        let mut idx = start;
        while idx < end {
            match &items[idx] {
                InlineItem::Box {
                    node,
                    pseudo,
                    owners,
                    size,
                    baseline,
                } => {
                    let key = match *pseudo {
                        Some(slot) => BoxKey::Generated { owner: *node, slot },
                        None => BoxKey::Element(*node),
                    };
                    let (owners, size, baseline) = (owners.clone(), *size, *baseline);
                    self.place_box(idx, key, &owners, size, baseline, false);
                    idx += 1;
                }
                InlineItem::Text { .. } | InlineItem::Wbr { .. } => {
                    let run_start = idx;
                    while idx < end && matches!(items[idx], InlineItem::Text { .. } | InlineItem::Wbr { .. }) {
                        idx += 1;
                    }
                    let followed_by_box = matches!(items.get(idx), Some(InlineItem::Box { .. }));
                    self.place_text_group(
                        &mut items[run_start..idx],
                        run_start,
                        followed_by_box,
                        false,
                        font_system,
                    );
                }
                InlineItem::Break { node, owners } => {
                    let (node, owners) = (*node, owners.clone());
                    self.place_break(node, &owners);
                    idx += 1;
                }
            }
        }
    }

    fn measure_cluster_width(&self, cluster: &[InlineItem], global_start: usize, font_system: &mut FontSystem) -> f32 {
        let mut total = 0.0;
        let mut sim_opened: HashSet<BoxKey> = HashSet::new();
        let mut idx = 0;
        while idx < cluster.len() {
            match &cluster[idx] {
                InlineItem::Box {
                    node,
                    pseudo,
                    owners,
                    size,
                    baseline,
                } => {
                    let g_idx = global_start + idx;
                    let eff_owners = effective_owners(self.state, self.root, self.root, owners, None);
                    let style = super::edges::item_style(self.state, *node, *pseudo);
                    let metrics = box_metrics(style, *size, *baseline, self.width);
                    total += self.sim_edge_width(&eff_owners, g_idx, g_idx, &mut sim_opened);
                    total += metrics.margin_left + size[0] + metrics.margin_right;
                    idx += 1;
                }
                InlineItem::Text { .. } | InlineItem::Wbr { .. } => {
                    let run_start = idx;
                    while idx < cluster.len()
                        && matches!(cluster[idx], InlineItem::Text { .. } | InlineItem::Wbr { .. })
                    {
                        idx += 1;
                    }
                    let followed_by_box = matches!(cluster.get(idx), Some(InlineItem::Box { .. }));
                    let mut probe = cluster[run_start..idx].to_vec();
                    prepare_text_items(
                        self.state,
                        &mut probe,
                        InlinePreparation {
                            starts_after_content: true,
                            preserve_trailing_space: followed_by_box,
                        },
                    );
                    let runs = self.shaping_runs(&probe);
                    let mut slice_idx = 0;
                    while slice_idx < probe.len() {
                        let slice_end = piece_end(&runs, slice_idx);
                        let owners = self.piece_owners(&probe[slice_idx..slice_end]);
                        let g_start = global_start + run_start + slice_idx;
                        let g_end = global_start + run_start + slice_end - 1;
                        let shape = self.shape_items(&probe[slice_idx..slice_end], f32::INFINITY, font_system);
                        total += self.sim_edge_width(&owners, g_start, g_end, &mut sim_opened);
                        if let Some(first) = shape.lines.first() {
                            total += shaped_line_width(first);
                        }
                        if shape.lines.len() > 1 {
                            return total;
                        }
                        slice_idx = slice_end;
                    }
                }
                InlineItem::Break { .. } => break,
            }
        }
        total
    }

    fn sim_edge_width(
        &self,
        owners: &[BoxKey],
        start_idx: usize,
        end_idx: usize,
        sim_opened: &mut HashSet<BoxKey>,
    ) -> f32 {
        let mut extra = 0.0;
        for &owner in owners {
            let edge = self.owner_edge(owner);
            let opens_here = !self.opened_owners.contains(&owner)
                && !sim_opened.contains(&owner)
                && self
                    .owner_spans
                    .get(&owner)
                    .is_some_and(|&(first, _)| first >= start_idx);
            let closes_here = self.owner_spans.get(&owner).is_some_and(|&(_, last)| last <= end_idx);
            if opens_here {
                extra += edge.start().margin + edge.start().bp;
                sim_opened.insert(owner);
            }
            if closes_here {
                extra += edge.end().bp + edge.end().margin;
            }
        }
        extra
    }
}
