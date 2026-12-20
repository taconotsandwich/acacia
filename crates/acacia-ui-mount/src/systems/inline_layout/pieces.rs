//! Text groups shaped a piece at a time.
//!
//! Text shapes as one run across the edges of the inline boxes it is in,
//! so kerning, ligatures and joining hold there, unless the edge breaks
//! shaping (CSS Text 3 §7.3): a box with horizontal margin, border or
//! padding there, or a change of font, font size or letter spacing.
//! Cosmic Text splits its runs where the font family, weight or style
//! changes but shapes a change of size or letter spacing within one run,
//! so a group whose text changes either, or that crosses an edged box, is
//! shaped in pieces between those boundaries. Each piece places its lines
//! with the edges of the boxes it opens and closes.

use acacia_core::Rect;
use acacia_ui_text::{FontSystem, PreparedText};

use crate::systems::geometry::stacking::BoxKey;

use super::edges::item_style;
use super::format::{Formatter, InlineItem, LineEdgeSpan, shaped_line_width};
use super::lines::EmptyFragment;
use super::wrapping::{can_wrap_between, item_owners, prepared_of, split_items_after_line, trim_leading_space};

/// What has to match on both sides of a boundary between two items for
/// their text to shape as one run there.
#[derive(PartialEq)]
pub(super) struct ShapingRun {
    /// The inline boxes the item is in that have horizontal margin,
    /// border or padding at their edges.
    edged: Vec<BoxKey>,
    font_size: f32,
    letter_spacing: f32,
}

impl ShapingRun {
    /// Whether text in this run can shape with no inline-box edges to
    /// place.
    pub(super) fn unedged(&self) -> bool {
        self.edged.is_empty()
    }
}

/// Where the piece of a group whose items run under `runs` that starts at
/// `start` ends.
pub(super) fn piece_end(runs: &[ShapingRun], start: usize) -> usize {
    let mut end = start + 1;
    while end < runs.len() && runs[end] == runs[start] {
        end += 1;
    }
    end
}

impl Formatter<'_> {
    /// The run each of `items` shapes in.
    pub(super) fn shaping_runs(&self, items: &[InlineItem]) -> Vec<ShapingRun> {
        items
            .iter()
            .map(|item| {
                let style = match item {
                    InlineItem::Text { node, pseudo, .. } | InlineItem::Box { node, pseudo, .. } => {
                        item_style(self.state, *node, *pseudo)
                    }
                    InlineItem::Break { node, .. } | InlineItem::Wbr { node, .. } => self.state.style(*node),
                };
                ShapingRun {
                    edged: item
                        .effective_owners(self.state, self.root)
                        .into_iter()
                        .filter(|&owner| self.owner_edge(owner).has_horizontal())
                        .collect(),
                    font_size: style.font_size,
                    letter_spacing: style.letter_spacing.resolve(),
                }
            })
            .collect()
    }

    /// Every inline box the items of `piece` are in, each once.
    pub(super) fn piece_owners(&self, piece: &[InlineItem]) -> Vec<BoxKey> {
        let mut owners = Vec::new();
        for item in piece {
            for owner in item.effective_owners(self.state, self.root) {
                if !owners.contains(&owner) {
                    owners.push(owner);
                }
            }
        }
        owners
    }

    /// Place a text group whose items run under `runs` a piece at a time.
    pub(super) fn place_pieces(
        &mut self,
        items: &mut [InlineItem],
        runs: &[ShapingRun],
        global_start: usize,
        allow_leading_break: bool,
        font_system: &mut FontSystem,
    ) {
        let mut idx = 0;
        while idx < items.len() {
            let end = piece_end(runs, idx);
            let owners = self.piece_owners(&items[idx..end]);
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

    fn place_edged_slice(
        &mut self,
        slice: &mut [InlineItem],
        owners: &[BoxKey],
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
                let at = self.bidi.map_or(0, |bidi| match &slice[0] {
                    InlineItem::Text { node, pseudo, text, .. } => {
                        bidi.text_offset(*node, *pseudo, text.source_offset(0))
                    }
                    InlineItem::Break { node, .. } | InlineItem::Wbr { node, .. } => {
                        bidi.mark_offset(BoxKey::Element(*node))
                    }
                    InlineItem::Box { node, pseudo, .. } => bidi.mark_offset(match pseudo {
                        Some(slot) => BoxKey::Generated {
                            owner: *node,
                            slot: *slot,
                        },
                        None => BoxKey::Element(*node),
                    }),
                });
                self.empty_fragments.push(EmptyFragment {
                    owners: owners.to_vec(),
                    line,
                    rect: Rect {
                        x: x + b_l,
                        y: 0.0,
                        width: 0.0,
                        height: self.default_line_height,
                    },
                    at,
                    visual: None,
                });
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
}
