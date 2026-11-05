use std::collections::{BTreeMap, BTreeSet};

use super::{Argument, Names};

impl Names {
    fn admitted(&self, features: Option<&BTreeMap<String, bool>>) -> Option<bool> {
        if self.feature_unknown {
            return None;
        }
        let projected = self
            .feature_gate
            .as_ref()
            .zip(features)
            .and_then(|(gate, values)| super::super::program::feature_admitted(gate, values));
        if projected == Some(false) {
            return projected;
        }
        (!self.feature_conditional).then_some(true)
    }

    /// Remove only proven disabled arms before considering a literal match.
    /// Unknown cfg/expansion may select a fallback and must retain its union.
    pub(in super::super) fn selected(
        &self,
        words: &[String],
        proven: &BTreeSet<Argument>,
        features: Option<&BTreeMap<String, bool>>,
    ) -> Vec<&Names> {
        if self.admitted(features) == Some(false) {
            return Vec::new();
        }
        let features = features.filter(|_| !self.feature_unknown);
        let words = if self.feature_unknown { &[] } else { words };
        let mut selected = vec![self];
        for branch in &self.matches {
            let arms = branch
                .arms
                .iter()
                .filter(|(_, names)| names.admitted(features) != Some(false))
                .collect::<Vec<_>>();
            let chosen = arms
                .iter()
                .all(|(_, names)| names.admitted(features) == Some(true))
                .then(|| {
                    branch
                        .first_argument
                        .as_ref()
                        .filter(|origin| proven.contains(*origin))
                        .and_then(|_| words.first())
                })
                .flatten();
            let kept = arms
                .iter()
                .copied()
                .filter(|(literals, _)| chosen.is_some_and(|word| literals.contains(word)))
                .collect::<Vec<_>>();
            let arms = if kept.is_empty() { arms } else { kept };
            for (_, names) in arms {
                selected.extend(names.selected(words, proven, features));
            }
        }
        selected
    }

    pub(in super::super) fn feature_names(&self, found: &mut BTreeSet<String>) {
        if self.feature_unknown {
            return;
        }
        if let Some(gate) = &self.feature_gate {
            found.extend(gate.referenced_features());
        }
        for branch in &self.matches {
            for (_, names) in &branch.arms {
                names.feature_names(found);
            }
        }
    }
}
