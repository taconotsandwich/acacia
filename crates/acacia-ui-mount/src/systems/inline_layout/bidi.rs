//! The embedding levels of a context's text (UAX #9).

use std::collections::HashMap;
use std::ops::Range;

use acacia_core::Entity;
use acacia_text::PreparedText;
use acacia_text::direction::bidi_controls;
use acacia_text::{Direction, UnicodeBidi};
use acacia_ui_style::PseudoElement;
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

use crate::ecs_dom::UITreeView;
use crate::mounted::MountedUIInstance;
use crate::systems::geometry::stacking::BoxKey;

use super::edges::{box_style, item_style};
use super::format::InlineItem;

const OBJECT_REPLACEMENT: char = '\u{fffc}';

type TextOffsets = HashMap<(Entity, Option<PseudoElement>), Vec<(usize, usize)>>;

pub(super) struct BidiText {
    levels: Vec<Level>,
    classes: Vec<BidiClass>,
    paragraphs: Vec<(Range<usize>, Level)>,
    texts: TextOffsets,
    marks: HashMap<BoxKey, usize>,
}

impl BidiText {
    pub(super) fn resolve(
        view: UITreeView<'_, '_>,
        state: &MountedUIInstance,
        root: Entity,
        items: &[InlineItem],
    ) -> Option<Self> {
        let root_style = view.style(root);
        let mut paragraph = Paragraph {
            view,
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
            paragraph.enter(&item.effective_owners(view, root));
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

    pub(super) fn text_offset(&self, node: Entity, pseudo: Option<PseudoElement>, source: usize) -> usize {
        let Some(segments) = self.texts.get(&(node, pseudo)) else {
            return 0;
        };
        let index = segments.partition_point(|&(start, _)| start <= source);
        segments
            .get(index.saturating_sub(1))
            .map_or(0, |&(start, at)| at + source.saturating_sub(start))
    }

    pub(super) fn mark_offset(&self, key: BoxKey) -> usize {
        self.marks.get(&key).copied().unwrap_or(0)
    }

    pub(super) fn level(&self, at: usize) -> u8 {
        self.levels
            .get(at)
            .copied()
            .unwrap_or_else(|| self.paragraph_level(at))
            .number()
    }

    pub(super) fn class(&self, at: usize) -> BidiClass {
        self.classes.get(at).copied().unwrap_or(BidiClass::L)
    }

    pub(super) fn paragraph_level(&self, at: usize) -> Level {
        let index = self.paragraphs.partition_point(|(range, _)| range.end <= at);
        self.paragraphs
            .get(index)
            .or(self.paragraphs.last())
            .map_or(Level::ltr(), |&(_, level)| level)
    }

    pub(super) fn paragraph_rtl(&self, at: usize) -> bool {
        self.paragraph_level(at).is_rtl()
    }

    pub(super) fn level_runs(
        &self,
        node: Entity,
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

struct Paragraph<'a, 'w> {
    view: UITreeView<'a, 'w>,
    state: &'a MountedUIInstance,
    text: String,
    root: Option<(&'static str, &'static str)>,
    open: Vec<(BoxKey, Option<(&'static str, &'static str)>)>,
    texts: TextOffsets,
    marks: HashMap<BoxKey, usize>,
    rtl_box: bool,
}

impl Paragraph<'_, '_> {
    fn open_root(&mut self) {
        if let Some((open, _)) = self.root {
            self.text.push_str(open);
        }
    }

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
            let style = box_style(self.view, self.state, owner);
            self.rtl_box |= style.direction == Direction::Rtl;
            let controls = bidi_controls(style.direction, style.unicode_bidi);
            if let Some((open, _)) = controls {
                self.text.push_str(open);
            }
            self.open.push((owner, controls));
        }
    }

    fn paragraph_break(&mut self) {
        self.text.push('\n');
        self.open_root();
        for (_, controls) in &self.open {
            if let Some((open, _)) = controls {
                self.text.push_str(open);
            }
        }
    }

    fn push_text(&mut self, node: Entity, pseudo: Option<PseudoElement>, text: &PreparedText) {
        let white_space = item_style(self.view, self.state, node, pseudo).white_space;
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
