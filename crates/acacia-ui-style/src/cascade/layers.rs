//! Cascade layer ordering table (CSS Cascade 5 § 6.4).

use std::collections::HashMap;

use crate::layer::LayerSegment;
use crate::media::MediaEnvironment;
use crate::parser::Stylesheet;

/// Globally scoped key for a cascade layer segment across stylesheets.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum LayerKey {
    Named(String),
    Anonymous(usize, u32),
}

impl LayerKey {
    fn from_segment(sheet_index: usize, segment: &LayerSegment) -> Self {
        match segment {
            LayerSegment::Named(name) => LayerKey::Named(name.clone()),
            LayerSegment::Anonymous(id) => LayerKey::Anonymous(sheet_index, *id),
        }
    }
}

#[derive(Default)]
struct LayerNode {
    children: HashMap<LayerKey, LayerNode>,
    child_order: Vec<LayerKey>,
    rank: usize,
}

impl LayerNode {
    fn register(&mut self, sheet_index: usize, path: &[LayerSegment]) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        let key = LayerKey::from_segment(sheet_index, first);
        if !self.children.contains_key(&key) {
            self.child_order.push(key.clone());
            self.children.insert(key.clone(), LayerNode::default());
        }
        self.children
            .get_mut(&key)
            .expect("inserted above")
            .register(sheet_index, rest);
    }

    fn assign_ranks(&mut self, next: &mut usize) {
        for key in &self.child_order {
            if let Some(child) = self.children.get_mut(key) {
                child.assign_ranks(next);
            }
        }
        self.rank = *next;
        *next += 1;
    }

    fn rank_of(&self, sheet_index: usize, path: &[LayerSegment]) -> Option<usize> {
        let Some((first, rest)) = path.split_first() else {
            return Some(self.rank);
        };
        let key = LayerKey::from_segment(sheet_index, first);
        self.children.get(&key)?.rank_of(sheet_index, rest)
    }
}

/// Maps every declared cascade layer across a list of stylesheets to a single
/// total-order rank.
///
/// Ranks start at `1` (rank `0` is reserved for SVG presentation attributes,
/// which sit below all author CSS including `@layer`). Nested sub-layers rank
/// strictly before their parent layer's unlayered rules, and the top-level
/// unlayered rank is strictly higher than every layer. For `!important`
/// declarations the cascade compares `usize::MAX - rank`, inverting the entire
/// layer order per CSS Cascade 5 § 6.4.3.
pub(crate) struct LayerRankTable {
    root: LayerNode,
}

impl LayerRankTable {
    pub(crate) fn from_stylesheets(stylesheets: &[Stylesheet], media: MediaEnvironment) -> Self {
        let mut root = LayerNode::default();
        for (sheet_index, stylesheet) in stylesheets.iter().enumerate() {
            for decl in &stylesheet.layer_order {
                if decl.condition.as_ref().is_none_or(|cond| cond.matches(media)) {
                    root.register(sheet_index, &decl.path);
                }
            }
            for rule in &stylesheet.rules {
                if !rule.layer.is_empty() && rule.applies_in(media) {
                    root.register(sheet_index, &rule.layer);
                }
            }
        }
        let mut next = 1usize;
        root.assign_ranks(&mut next);
        Self { root }
    }

    pub(crate) fn empty() -> Self {
        let mut root = LayerNode::default();
        let mut next = 1usize;
        root.assign_ranks(&mut next);
        Self { root }
    }

    pub(crate) const fn presentation_attr_rank() -> usize {
        0
    }

    pub(crate) fn unlayered_rank(&self) -> usize {
        self.root.rank
    }

    pub(crate) fn rank_of(&self, sheet_index: usize, path: &[LayerSegment]) -> usize {
        if path.is_empty() {
            return self.root.rank;
        }
        self.root.rank_of(sheet_index, path).unwrap_or(self.root.rank)
    }
}
