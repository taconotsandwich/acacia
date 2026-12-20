//! The embedding levels of a context's text (UAX #9), resolved once over
//! the whole of it, however it is cut into pieces to shape.
//!
//! The paragraph the levels are resolved over is the context's text in
//! source order as CSS Writing Modes 3 §2.4 builds it: an atomic inline is
//! U+FFFC, a forced break is a paragraph separator, and an inline box whose
//! `unicode-bidi` opens a level writes its controls (§2.4.2) around its
//! content. A paragraph separator ends every embedding (UAX #9 X8), so the
//! boxes still open across one open again after it. Collapsible line
//! endings and tabs read as the spaces they collapse to, so every source
//! byte keeps one paragraph byte.

use std::collections::HashMap;
use std::ops::Range;

use acacia_text::PreparedText;
use acacia_text::direction::bidi_controls;
use acacia_text::{Direction, UnicodeBidi};
use acacia_ui_style::PseudoElement;
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

use crate::mounted::MountedUIInstance;
use crate::systems::geometry::stacking::BoxKey;

use super::edges::{box_style, item_style};
use super::format::InlineItem;

/// U+FFFC OBJECT REPLACEMENT CHARACTER, which an atomic inline stands as.
const OBJECT_REPLACEMENT: char = '\u{fffc}';

/// Where the source of each text item, by node and pseudo-element, lands in
/// the paragraph text: from each source offset listed, the source runs on
/// byte for byte from the paragraph offset beside it.
type TextOffsets = HashMap<(u32, Option<PseudoElement>), Vec<(usize, usize)>>;

pub(super) struct BidiText {
    /// The embedding level of every byte of the paragraph text.
    levels: Vec<Level>,
    /// The class every byte of it had before the levels were resolved.
    classes: Vec<BidiClass>,
    /// Each paragraph's byte range and level, in order.
    paragraphs: Vec<(Range<usize>, Level)>,
    /// Where the source of each text item lands in the paragraph text.
    texts: TextOffsets,
    /// Where each atomic inline, forced break and word break opportunity
    /// sits in the paragraph text.
    marks: HashMap<BoxKey, usize>,
}

impl BidiText {
    /// The levels of the text `items` hold in `root`'s lines, or `None`
    /// when every level is even and every inline box runs left to right,
    /// which lays the text out in source order with each box's start on
    /// its left.
    pub(super) fn resolve(state: &MountedUIInstance, root: u32, items: &[InlineItem]) -> Option<Self> {
        let root_style = state.style(root);
        let mut paragraph = Paragraph {
            state,
            text: String::new(),
            root: match root_style.unicode_bidi {
                UnicodeBidi::BidiOverride | UnicodeBidi::IsolateOverride => {
                    bidi_controls(root_style.direction, UnicodeBidi::BidiOverride)
                }
                _ => None,
            },
            open: Vec::new(),
            texts: HashMap::new(),
            marks: HashMap::new(),
            rtl_box: false,
        };
        paragraph.open_root();
        for item in items {
            paragraph.enter(&item.effective_owners(state, root));
            match item {
                InlineItem::Text { node, pseudo, text, .. } => paragraph.push_text(*node, *pseudo, text),
                InlineItem::Break { node, .. } => {
                    paragraph.marks.insert(BoxKey::Element(*node), paragraph.text.len());
                    paragraph.paragraph_break();
                }
                InlineItem::Wbr { node, .. } => {
                    paragraph.marks.insert(BoxKey::Element(*node), paragraph.text.len());
                }
                InlineItem::Box { node, pseudo, .. } => {
                    let key = match pseudo {
                        Some(slot) => BoxKey::Generated {
                            owner: *node,
                            slot: *slot,
                        },
                        None => BoxKey::Element(*node),
                    };
                    paragraph.marks.insert(key, paragraph.text.len());
                    paragraph.text.push(OBJECT_REPLACEMENT);
                }
            }
        }
        let level = match root_style.unicode_bidi {
            UnicodeBidi::Plaintext => None,
            _ => Some(match root_style.direction {
                Direction::Ltr => Level::ltr(),
                Direction::Rtl => Level::rtl(),
            }),
        };
        let right_to_left = |c: char| {
            matches!(
                bidi_class(c),
                BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
            )
        };
        if !paragraph.rtl_box && level != Some(Level::rtl()) && !paragraph.text.chars().any(right_to_left) {
            return None;
        }
        let info = BidiInfo::new(&paragraph.text, level);
        if !paragraph.rtl_box && info.levels.iter().all(|level| level.is_ltr()) {
            return None;
        }
        Some(Self {
            paragraphs: info
                .paragraphs
                .iter()
                .map(|paragraph| (paragraph.range.clone(), paragraph.level))
                .collect(),
            levels: info.levels,
            classes: info.original_classes,
            texts: paragraph.texts,
            marks: paragraph.marks,
        })
    }

    /// Where source offset `source` of the text item of `node` and `pseudo`
    /// lands in the paragraph text.
    pub(super) fn text_offset(&self, node: u32, pseudo: Option<PseudoElement>, source: usize) -> usize {
        let Some(segments) = self.texts.get(&(node, pseudo)) else {
            return 0;
        };
        let index = segments.partition_point(|&(start, _)| start <= source);
        segments
            .get(index.saturating_sub(1))
            .map_or(0, |&(start, at)| at + source.saturating_sub(start))
    }

    /// Where the atomic inline, forced break or word break opportunity
    /// `key` sits in the paragraph text.
    pub(super) fn mark_offset(&self, key: BoxKey) -> usize {
        self.marks.get(&key).copied().unwrap_or(0)
    }

    /// The level of the paragraph byte at `at`.
    pub(super) fn level(&self, at: usize) -> u8 {
        self.levels
            .get(at)
            .copied()
            .unwrap_or_else(|| self.paragraph_level(at))
            .number()
    }

    /// The class the paragraph byte at `at` had before its level was
    /// resolved.
    pub(super) fn class(&self, at: usize) -> BidiClass {
        self.classes.get(at).copied().unwrap_or(BidiClass::L)
    }

    /// The level of the paragraph the byte at `at` is in.
    pub(super) fn paragraph_level(&self, at: usize) -> Level {
        let index = self.paragraphs.partition_point(|(range, _)| range.end <= at);
        self.paragraphs
            .get(index)
            .or(self.paragraphs.last())
            .map_or(Level::ltr(), |&(_, level)| level)
    }

    /// Whether the paragraph the byte at `at` is in runs right to left.
    pub(super) fn paragraph_rtl(&self, at: usize) -> bool {
        self.paragraph_level(at).is_rtl()
    }

    /// `text`, the prepared text of the item of `node` and `pseudo`, cut
    /// where its level changes, each piece with its level.
    pub(super) fn level_runs(
        &self,
        node: u32,
        pseudo: Option<PseudoElement>,
        text: &PreparedText,
    ) -> Vec<(PreparedText, u8)> {
        let prepared = text.as_str();
        let mut runs: Vec<(Range<usize>, u8)> = Vec::new();
        for (offset, character) in prepared.char_indices() {
            let level = self.level(self.text_offset(node, pseudo, text.source_offset(offset)));
            let end = offset + character.len_utf8();
            match runs.last_mut() {
                Some((range, run_level)) if *run_level == level => range.end = end,
                _ => runs.push((offset..end, level)),
            }
        }
        if let [(_, level)] = runs.as_slice() {
            return vec![(text.clone(), *level)];
        }
        runs.into_iter()
            .map(|(range, level)| (text.slice_prepared(range), level))
            .collect()
    }
}

/// The paragraph text of a context as it is written out.
struct Paragraph<'a> {
    state: &'a MountedUIInstance,
    text: String,
    /// The override the root wraps all of its content in, if it is one.
    root: Option<(&'static str, &'static str)>,
    /// The inline boxes the text written last is in, outermost first, each
    /// with the controls it opens and closes its content with.
    open: Vec<(BoxKey, Option<(&'static str, &'static str)>)>,
    texts: TextOffsets,
    marks: HashMap<BoxKey, usize>,
    /// Whether any of the boxes runs right to left.
    rtl_box: bool,
}

impl Paragraph<'_> {
    fn open_root(&mut self) {
        if let Some((open, _)) = self.root {
            self.text.push_str(open);
        }
    }

    /// Close the boxes the text so far is in that `owners` is not, innermost
    /// first, and open those of `owners` it is not yet in, outermost first.
    fn enter(&mut self, owners: &[BoxKey]) {
        let common = self
            .open
            .iter()
            .zip(owners)
            .take_while(|((open, _), owner)| open == *owner)
            .count();
        while self.open.len() > common {
            if let Some((_, Some((_, close)))) = self.open.pop() {
                self.text.push_str(close);
            }
        }
        for &owner in &owners[common..] {
            let style = box_style(self.state, owner);
            self.rtl_box |= style.direction == Direction::Rtl;
            let controls = bidi_controls(style.direction, style.unicode_bidi);
            if let Some((open, _)) = controls {
                self.text.push_str(open);
            }
            self.open.push((owner, controls));
        }
    }

    /// End the paragraph, and open the next one inside the boxes this one
    /// ended in.
    fn paragraph_break(&mut self) {
        self.text.push('\n');
        self.open_root();
        for (_, controls) in &self.open {
            if let Some((open, _)) = controls {
                self.text.push_str(open);
            }
        }
    }

    fn push_text(&mut self, node: u32, pseudo: Option<PseudoElement>, text: &PreparedText) {
        let white_space = item_style(self.state, node, pseudo).white_space;
        let mut segments = vec![(0, self.text.len())];
        for (offset, character) in text.source().char_indices() {
            match character {
                '\n' if white_space.preserves_breaks() => {
                    segments.push((offset, self.text.len()));
                    self.paragraph_break();
                    segments.push((offset + 1, self.text.len()));
                }
                '\t' if white_space.preserves_spaces() => self.text.push('\t'),
                '\n' | '\r' | '\t' => self.text.push(' '),
                _ => self.text.push(character),
            }
        }
        self.texts.insert((node, pseudo), segments);
    }
}
