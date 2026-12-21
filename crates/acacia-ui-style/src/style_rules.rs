use std::collections::{HashMap, HashSet};
use std::ops::Deref;

use acacia_core::Entity;

use crate::parser::StyleRule;
use crate::selector::{DomAccess, PseudoElement, SelectorKey};

type SelectorIndex = (usize, usize);

/// Immutable rules and their selector candidates, built together.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleRules {
    rules: Vec<StyleRule>,
    candidates: CandidateIndex,
    structural: CandidateIndex,
    attribute_reads: HashSet<String>,
}

#[derive(Debug, Default, Clone, PartialEq)]
struct CandidateIndex {
    ids: HashMap<String, Vec<SelectorIndex>>,
    classes: HashMap<String, Vec<SelectorIndex>>,
    tags: HashMap<String, Vec<SelectorIndex>>,
    unkeyed: Vec<SelectorIndex>,
}

impl From<Vec<StyleRule>> for StyleRules {
    fn from(rules: Vec<StyleRule>) -> Self {
        let mut indexed = Self {
            rules,
            candidates: CandidateIndex::default(),
            structural: CandidateIndex::default(),
            attribute_reads: HashSet::new(),
        };
        for (rule_index, rule) in indexed.rules.iter().enumerate() {
            for (selector_index, selector) in rule.selectors.iter().enumerate() {
                let position = (rule_index, selector_index);
                indexed.candidates.insert(selector.key(), position);
                let mut reads_attributes = false;
                selector.visit_attribute_reads(&mut |name| {
                    reads_attributes = true;
                    if !indexed.attribute_reads.contains(name) {
                        indexed.attribute_reads.insert(name.to_owned());
                    }
                });
                if selector.reads_structure()
                    || reads_attributes
                    || selector.pseudo_element() == Some(PseudoElement::Picker)
                {
                    indexed.structural.insert(selector.key(), position);
                }
            }
        }
        indexed
    }
}

impl StyleRules {
    pub(crate) fn reads_attribute(&self, name: &str) -> bool {
        self.attribute_reads.contains(name)
    }

    pub(crate) fn candidates(&self, dom: &dyn DomAccess, node: Entity) -> Vec<SelectorIndex> {
        self.candidates.get(dom, node)
    }

    pub(crate) fn structural_candidates(&self, dom: &dyn DomAccess, node: Entity) -> Vec<SelectorIndex> {
        self.structural.get(dom, node)
    }
}

impl CandidateIndex {
    fn insert(&mut self, key: Option<SelectorKey<'_>>, position: SelectorIndex) {
        let (buckets, key) = match key {
            Some(SelectorKey::Id(key)) => (&mut self.ids, key),
            Some(SelectorKey::Class(key)) => (&mut self.classes, key),
            Some(SelectorKey::Tag(key)) => (&mut self.tags, key),
            None => {
                self.unkeyed.push(position);
                return;
            }
        };
        buckets.entry(key.to_owned()).or_default().push(position);
    }

    fn get(&self, dom: &dyn DomAccess, node: Entity) -> Vec<SelectorIndex> {
        let mut candidates = self.unkeyed.clone();
        let tag = dom.tag(node);
        let tag_bucket = if tag.bytes().any(|b| b.is_ascii_uppercase()) {
            self.tags.get(&tag.to_ascii_lowercase())
        } else {
            self.tags.get(tag)
        };
        let buckets = dom
            .id(node)
            .and_then(|id| self.ids.get(id))
            .into_iter()
            .chain(tag_bucket)
            .chain(dom.classes(node).iter().filter_map(|class| self.classes.get(class)));
        for bucket in buckets {
            candidates.extend_from_slice(bucket);
        }
        // Preserve rule and selector order, including when a DOM reports a
        // class more than once. Cascade ties must keep their authored order.
        candidates.sort_unstable();
        candidates.dedup();
        candidates
    }
}

impl Deref for StyleRules {
    type Target = [StyleRule];

    fn deref(&self) -> &Self::Target {
        &self.rules
    }
}

impl<'a> IntoIterator for &'a StyleRules {
    type Item = &'a StyleRule;
    type IntoIter = std::slice::Iter<'a, StyleRule>;

    fn into_iter(self) -> Self::IntoIter {
        self.rules.iter()
    }
}

impl IntoIterator for StyleRules {
    type Item = StyleRule;
    type IntoIter = std::vec::IntoIter<StyleRule>;

    fn into_iter(self) -> Self::IntoIter {
        self.rules.into_iter()
    }
}
