//! What a document's stylesheets declare besides one plain rule per selector.
//!
//! A rule can stand under a condition, ask about a custom state, style a
//! pseudo-element, or move an element over time through a `@keyframes` rule.
//! All four are facts the engine's own stylesheet parser already establishes
//! while it reads the CSS an author wrote, so this module asks it and reports
//! what came back. It parses no CSS of its own, spells no condition, and keeps
//! no list of state or animation names: a `@container` form the engine learns
//! to read, or a state a rule starts asking about, reaches an inspector
//! without anything here being changed.
//!
//! Nothing here is edited through these rows. A condition, a state and a
//! keyframe are written in CSS source, which is edited as source; this says
//! what the source declares so an author can see what a document responds to.

use acacia_ui_style::{
    PseudoElement, Stylesheet, any_rule_targets, custom_state_name, parse_stylesheet,
};

use super::UiStylesheetSource;

/// Where a condition asks its question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiStyleConditionKind {
    /// A `@media` condition, asked once of the surface the document is shown
    /// on.
    Surface,
    /// A `@container` condition, asked of a box inside the document, and so
    /// answered per element.
    Container,
}

/// One condition a document's rules are written under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiStyleCondition {
    /// Where it asks its question.
    pub kind: UiStyleConditionKind,
    /// The condition as the engine writes it back, which is what an author
    /// reads and what the same parser accepts again.
    pub text: String,
    /// The style source that carries it.
    pub source_key: String,
    /// How many rules stand under it.
    pub rules: usize,
}

/// One `@keyframes` rule a document declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiStyleAnimation {
    /// The name an `animation-name` matches against.
    pub name: String,
    /// How many blocks the rule holds.
    pub blocks: usize,
    /// The style source that declares it.
    pub source_key: String,
}

/// What a document's style sources declare beyond plain rules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiStyleFacts {
    /// Every condition rules are written under, first appearance first.
    pub conditions: Vec<UiStyleCondition>,
    /// Every custom state the rules ask about, named once and sorted, so an
    /// author sees the states this document has without reading its CSS.
    pub states: Vec<String>,
    /// The pseudo-elements some rule styles, in the engine's own order.
    pub pseudo_elements: Vec<&'static str>,
    /// Every `@keyframes` rule, in the order the sources declare them.
    pub animations: Vec<UiStyleAnimation>,
}

impl UiStyleFacts {
    /// Whether the sources declare nothing beyond plain rules.
    pub fn is_empty(&self) -> bool {
        self.conditions.is_empty()
            && self.states.is_empty()
            && self.pseudo_elements.is_empty()
            && self.animations.is_empty()
    }
}

/// Read what `sources` declare, through the engine's own stylesheet parser.
///
/// A source the parser refuses whole is skipped rather than guessed at: the
/// style rows already carry the author-facing diagnostics for it, and a
/// half-read sheet would report facts the runtime does not have.
pub fn ui_style_facts(sources: &[UiStylesheetSource<'_>]) -> UiStyleFacts {
    let parsed = sources
        .iter()
        .filter_map(|source| {
            parse_stylesheet(source.css)
                .ok()
                .map(|sheet| (source.key.to_string(), sheet))
        })
        .collect::<Vec<_>>();

    let mut facts = UiStyleFacts::default();
    let mut states = Vec::new();
    for (key, sheet) in &parsed {
        collect_conditions(key, sheet, &mut facts.conditions);
        for rule in &sheet.rules {
            for state in rule.custom_states() {
                if let Some(name) = custom_state_name(state) {
                    if !states.contains(&name) {
                        states.push(name);
                    }
                }
            }
        }
        for keyframes in &sheet.keyframes {
            facts.animations.push(UiStyleAnimation {
                name: keyframes.name.clone(),
                blocks: keyframes.blocks.len(),
                source_key: key.clone(),
            });
        }
    }
    states.sort();
    facts.states = states;

    let sheets = parsed
        .into_iter()
        .map(|(_, sheet)| sheet)
        .collect::<Vec<_>>();
    facts.pseudo_elements = PseudoElement::ALL
        .into_iter()
        .filter(|slot| any_rule_targets(&sheets, *slot))
        .map(PseudoElement::css_name)
        .collect();

    facts
}

/// Append every condition `sheet`'s rules stand under, counting the rules that
/// stand under each.
fn collect_conditions(key: &str, sheet: &Stylesheet, conditions: &mut Vec<UiStyleCondition>) {
    for rule in &sheet.rules {
        let mut written = Vec::new();
        if let Some(condition) = &rule.condition {
            written.push((UiStyleConditionKind::Surface, condition.to_string()));
        }
        for container in &rule.containers {
            written.push((UiStyleConditionKind::Container, container.to_string()));
        }
        for (kind, text) in written {
            match conditions
                .iter_mut()
                .find(|seen| seen.kind == kind && seen.text == text && seen.source_key == key)
            {
                Some(seen) => seen.rules += 1,
                None => conditions.push(UiStyleCondition {
                    kind,
                    text,
                    source_key: key.to_string(),
                    rules: 1,
                }),
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/ui_document/style_facts.rs"]
mod tests;
